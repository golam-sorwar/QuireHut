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
    link,
    navigation::Target,
    profiles,
    project::{Movement, Status},
    readers::Command,
    Action, Host, Request,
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
        Event::SplitLink { view, url } => {
            let Some(page) = page(view).filter(|p| p.shown.get() && !p.closed.get()) else {
                return;
            };
            let Some(url) = link::destination(url.as_str()) else {
                return page.refuse();
            };
            let request = Request::Link(view.0, page.link_revision.get(), url, Target::Split);
            let _ = channel.send_event(Action::Navigate(request));
        }
        Event::Popup {
            opener,
            view,
            by_click,
            empty,
            ..
        } => {
            let Some(page) = page(opener) else { return };
            // Nobody takes over a window that came by itself, and the engine ends it.
            if !by_click || !page.shown.get() {
                return page.refuse();
            }
            page.popup.set(view.0);
            page.popup_empty.set(empty);
            let _ = channel.send_event(Action::Engine(event));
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
                    page.saves.borrow_mut().retain(|save| save.item.id != id);
                    page.heir.replace(Rc::downgrade(&opener));
                    opener.receive(id, &name, &url, total, Some(page.clone()), false);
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
    /// Empty until the website supplies a name and the destination has been checked.
    part: PathBuf,
    /// A page save has no unfinished file in Downloads to remove or rename.
    export: bool,
    /// The window that opened for this file. The engine ends the download with it.
    carrier: Option<Rc<Page>>,
}

/// Reserve a single place from the first event, even if the website never sends its headers.
fn reserve(saves: &mut Vec<Save>, id: u64) -> bool {
    if let Some(save) = saves.iter().find(|save| save.item.id == id) {
        return save.item.phase.busy() && save.part.as_os_str().is_empty();
    }
    if !room(saves.iter().map(|save| &save.item)) {
        return false;
    }
    saves.push(Save {
        item: Item {
            id,
            phase: Phase::Receiving,
            origin: String::new(),
            name: String::new(),
            bytes: 0,
            total: None,
            message: "",
            path: None,
        },
        part: PathBuf::new(),
        export: false,
        carrier: None,
    });
    true
}

/// A view may already have the request before the first event, and keep it until we answer `Named`.
fn active_downloads(saves: &[Save], mut pending: Vec<u64>) -> Vec<u64> {
    for save in saves {
        if save.item.phase.busy() && !pending.contains(&save.item.id) {
            pending.push(save.item.id);
        }
    }
    pending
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
    /// A queued menu request belongs only to the page that was in view.
    link_revision: Cell<u64>,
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
            link_revision: Cell::default(),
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
            self.link_revision.set(self.link_revision.get().wrapping_add(1));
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
            self.receive(id, &name, &url, total, None, false);
        } else if let DownloadState::Saving { name, url } = state {
            self.receive(id, &name, &url, None, None, true);
        } else if matches!(state, DownloadState::Preparing) {
            if !reserve(&mut self.saves.borrow_mut(), id) {
                return self.view.cancel_download(id);
            }
        } else {
            let mut saves = self.saves.borrow_mut();
            // The address itself may have been refused before WebKit started the download.
            if matches!(state, DownloadState::Failed) {
                reserve(&mut saves, id);
            }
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
                #[cfg(target_os = "macos")]
                DownloadState::Exported { file } => {
                    let saved = ff_broker::Identity::of_file(file.file());
                    let result = saved.ok().filter(|_| save.export).and_then(|identity| {
                        let (name, path) = keep(&save.part, &save.item.name, |to| file.publish(to)).ok()?;
                        crate::browser_process::unchanged(&path, &identity).then_some((name, path, identity))
                    });
                    if let Some((name, path, identity)) = result {
                        save.item.bytes = identity.len;
                        save.item.path = Some((path, identity));
                        save.item.name = name;
                        save.item.phase = Phase::Done;
                    } else {
                        save.item.phase = Phase::Failed;
                        save.item.message = NOT_MADE;
                    }
                }
                DownloadState::Finished if !save.export => {
                    let saved = ff_broker::Identity::of(&save.part);
                    match finish(&save.part, &save.item.name) {
                        Ok((name, path)) => {
                            // A small file can finish before the engine ever reports how much is there.
                            if let Ok(identity) = saved {
                                save.item.bytes = identity.len;
                                save.item.path = Some((path, identity));
                            } else {
                                save.item.message = crate::browser_process::UNVERIFIED;
                            }
                            save.item.name = name;
                            save.item.phase = Phase::Done;
                        }
                        Err(_) => {
                            if saved
                                .as_ref()
                                .is_ok_and(|identity| crate::browser_process::unchanged(&save.part, identity))
                            {
                                let _ = fs::remove_file(&save.part);
                            }
                            save.item.phase = Phase::Failed;
                            save.item.message = WRITE_ERROR;
                        }
                    }
                }
                DownloadState::Cancelled => save.item.phase = Phase::Cancelled,
                DownloadState::Failed => {
                    save.item.phase = Phase::Failed;
                    save.item.message = INCOMPLETE;
                }
                DownloadState::Finished | DownloadState::NotMade => {
                    save.item.phase = Phase::Failed;
                    save.item.message = NOT_MADE;
                }
                DownloadState::Preparing | DownloadState::Named { .. } | DownloadState::Saving { .. } => {}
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

    fn receive(&self, id: u64, name: &str, url: &Url, total: Option<u64>, carrier: Option<Rc<Page>>, export: bool) {
        let page = self.view.state().url.map(String::from).unwrap_or_default();
        let origin = source(url.as_str(), &page);
        if !reserve(&mut self.saves.borrow_mut(), id) {
            return carrier.as_deref().unwrap_or(self).view.save_download(id, None);
        }
        let folder = folder().unwrap_or_default();
        if folder.is_absolute() && !export {
            sweep(&folder);
        }
        let part = folder.join(format!("{UNFINISHED}{}-{id}.part", std::process::id()));
        let ready = origin.is_some() && part.is_absolute();
        {
            let mut saves = self.saves.borrow_mut();
            let Some(save) = saves
                .iter_mut()
                .find(|save| save.item.id == id && save.item.phase.busy())
            else {
                return;
            };
            save.item.origin = origin.unwrap_or_default();
            save.item.name = suggested(name);
            save.item.total = total;
            if ready {
                save.part = part.clone();
                save.export = export;
                save.carrier = carrier.clone();
            } else {
                save.item.phase = Phase::Failed;
                save.item.message = NO_FOLDER;
            }
        }
        carrier
            .as_deref()
            .unwrap_or(self)
            .view
            .save_download(id, ready.then_some(part));
    }

    fn cancel(&self, id: u64) {
        let carrier = self
            .saves
            .borrow_mut()
            .iter_mut()
            .find(|save| save.item.id == id)
            .and_then(|save| {
                // A finished page can still be in the event queue. Refuse it before asking the engine to stop.
                if save.export && save.item.phase.busy() {
                    save.item.phase = Phase::Cancelled;
                }
                save.carrier.clone()
            });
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
fn keep(part: &Path, name: &str, publish: impl Fn(&Path) -> io::Result<()>) -> io::Result<(String, PathBuf)> {
    let (stem, extension) = name.rfind('.').map_or((name, ""), |i| name.split_at(i));
    for n in 1..=1000 {
        let name = if n == 1 {
            name.to_owned()
        } else {
            numbered(stem, n, extension)
        };
        let to = part.with_file_name(&name);
        match publish(&to) {
            Ok(()) => return Ok((name, to)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

fn finish(part: &Path, name: &str) -> io::Result<(String, PathBuf)> {
    #[cfg(windows)]
    mark(part)?;
    keep(part, name, |to| {
        // A second name for the same file never replaces another file, which renaming could.
        match fs::hard_link(part, to) {
            Ok(()) => {
                // Another program may still read the first name. `sweep` removes it the next time.
                let _ = fs::remove_file(part);
                return Ok(());
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Err(error),
            Err(_) => {}
        }
        // Some disks know no second names. An empty file then holds the place, and only that one is replaced.
        fs::File::create_new(to)?;
        fs::rename(part, to).inspect_err(|_| {
            let _ = fs::remove_file(to);
        })
    })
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
            if !visible {
                self.0.link_revision.set(self.0.link_revision.get().wrapping_add(1));
            }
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
        !active_downloads(&self.0.saves.borrow(), self.0.view.pending_downloads()).is_empty()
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
        let ids = active_downloads(&self.0.saves.borrow(), self.0.view.pending_downloads());
        for save in self.0.saves.borrow_mut().iter_mut() {
            if save.item.phase.busy() {
                save.item.phase = Phase::Cancelled;
            }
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
    fn link_revision_current(&self, revision: u64) -> bool {
        self.0.shown.get() && !self.0.closed.get() && self.0.link_revision.get() == revision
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

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn a_saved_page_keeps_its_identity_and_leaves_a_taken_name_alone() {
        let downloads = tempfile::tempdir().unwrap();
        let folder = downloads.path().canonicalize().unwrap();
        let stage = tempfile::tempdir_in(&folder).unwrap();
        let part = stage.path().join("page.part");
        fs::write(&part, b"new page").unwrap();
        let saved = ff_broker::Identity::of(&part).unwrap();
        fs::write(folder.join("page.pdf"), b"mine").unwrap();
        let (_, path) = keep(&folder.join("unused"), "page.pdf", |to| fs::hard_link(&part, to)).unwrap();
        assert_eq!(path, folder.join("page (2).pdf"));
        assert_eq!(fs::read(folder.join("page.pdf")).unwrap(), b"mine");
        fs::remove_file(&part).unwrap();
        assert!(crate::browser_process::unchanged(&path, &saved));
        assert_eq!(fs::read(path).unwrap(), b"new page");
    }

    #[test]
    fn a_download_counts_once_before_and_after_the_website_names_it() {
        let mut saves = Vec::new();
        // The request or export exists, but the engine has not delivered its first event yet.
        assert_eq!(active_downloads(&saves, vec![7]), [7]);
        assert!(reserve(&mut saves, 7));
        assert_eq!(active_downloads(&saves, vec![7, 8]), [7, 8]);
        assert!(saves[0].part.as_os_str().is_empty());
        // The name takes the same place even if the list has filled up in the meantime.
        for id in 8..=16 {
            assert!(reserve(&mut saves, id));
        }
        assert!(!reserve(&mut saves, 17));
        assert!(reserve(&mut saves, 7));
        assert_eq!(saves.len(), 10);
        assert_eq!(active_downloads(&saves, vec![]).len(), 10);
    }

    #[test]
    fn a_late_name_cannot_restart_a_cancelled_or_failed_download() {
        for phase in [Phase::Cancelled, Phase::Failed] {
            let mut saves = Vec::new();
            assert!(reserve(&mut saves, 1));
            saves[0].item.phase = phase;
            assert!(!reserve(&mut saves, 1));
            assert!(active_downloads(&saves, vec![]).is_empty());
        }
    }
}
