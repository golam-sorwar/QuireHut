//! System webviews in a separate process. Only the trusted toolbar receives IPC.
//! A website has no bridge to the desktop.
mod actions;
mod address;
mod article;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod attachments;
mod backend;
mod choices;
pub(crate) use backend::available;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod download_file;
#[cfg(feature = "project-preview")]
mod download_item;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod downloads;
mod draft;
mod editor;
mod groups;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod keys_gtk;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod leave;
mod library;
#[cfg(any(test, feature = "project-preview"))]
mod link;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod link_gtk;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod local_proxy;
#[cfg(any(test, target_os = "macos"))]
mod menu;
mod navigation;
mod profile_id;
#[cfg(feature = "project-preview")]
mod profiles;
mod project;
#[cfg(feature = "project-preview")]
mod public_proxy;
#[cfg(feature = "project-preview")]
mod quit;
mod readers;
mod resources;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod selection;
mod session;
mod site_prefs;
mod studio;
mod tabs;
mod window;
use actions::{listen, Action};
use navigation::{Navigation, Request};
#[cfg(feature = "project-preview")]
use profiles::DataRequest;
use tabs::{Page, Tabs};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::run_return::EventLoopExtRunReturn,
    window::WindowBuilder,
};
#[cfg(target_os = "linux")]
use window::campus;
#[cfg(any(target_os = "macos", feature = "project-preview"))]
use window::press;
use window::{Document, Host};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Gives a text to Markdown Studio through the app, which also comes to the front when the person wants to see it.
fn write_frame(frame: &str, show: bool) -> std::result::Result<(), &'static str> {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    if out.write_all(frame.as_bytes()).and_then(|()| out.flush()).is_err() {
        return Err("Could not send to Markdown Studio.");
    }
    if show {
        let _ = writeln!(out, "return-to-app");
    }
    Ok(())
}

fn hand_over(frame: &str, show: bool, tab: &mut readers::Tab) -> Option<&'static str> {
    let problem = write_frame(frame, show).err();
    if let Some(sent) = tab.sent.as_mut().filter(|_| problem.is_some()) {
        sent.lost();
    }
    problem
}

/// The Browser does not close after all.
#[cfg(feature = "project-preview")]
fn stay<V>(tabs: &mut Tabs<V>, owner: &mut Option<u64>) {
    tabs.stay();
    if let Some(id) = owner.take() {
        close_reply(id, "stay");
    }
}

fn close_reply(id: u64, state: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout().lock(), "close:{id}:{state}");
}

/// Where the files of websites go. A build that opens no websites has no such place.
pub(crate) fn downloads_folder() -> Option<std::path::PathBuf> {
    #[cfg(feature = "project-preview")]
    return download_item::folder();
    #[cfg(not(feature = "project-preview"))]
    None
}

/// Each connection of a website takes two open files in the guard. Some systems start a program with only 256.
#[cfg(all(unix, feature = "project-preview"))]
fn allow_open_files() {
    const WANTED: libc::rlim_t = 8192;
    // SAFETY: both calls only read or write the structure they are given.
    unsafe {
        let mut limit: libc::rlimit = std::mem::zeroed();
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) == 0 && limit.rlim_cur < WANTED {
            limit.rlim_cur = WANTED.min(limit.rlim_max);
            libc::setrlimit(libc::RLIMIT_NOFILE, &limit);
        }
    }
}

/// The event loop of GTK sleeps until something happens and does not look at the clock. This wakes it once, at the
/// time it waits for.
#[cfg(target_os = "linux")]
#[derive(Default)]
struct Alarm(Option<(std::time::Instant, gtk::glib::Source)>);

#[cfg(target_os = "linux")]
impl Alarm {
    fn set(&mut self, flow: ControlFlow) {
        let next = match flow {
            ControlFlow::WaitUntil(at) => Some(at),
            _ => None,
        };
        if self.0.as_ref().map(|(at, _)| *at) == next {
            return;
        }
        if let Some((_, old)) = self.0.take() {
            old.destroy();
        }
        self.0 = next.map(|at| {
            // GTK counts whole milliseconds. Waking too early would leave nobody to wake it again.
            let left = at.saturating_duration_since(std::time::Instant::now()) + std::time::Duration::from_millis(1);
            let priority = gtk::glib::Priority::DEFAULT;
            let timer = gtk::glib::timeout_source_new(left, None, priority, || gtk::glib::ControlFlow::Break);
            timer.attach(None);
            (at, timer)
        });
    }
}

pub fn run(root: Option<std::path::PathBuf>) -> Result<()> {
    #[cfg(all(unix, feature = "project-preview"))]
    allow_open_files();
    if !available() {
        return Err("Browser is unavailable. Use your default browser instead.".into());
    }
    let mut events = EventLoopBuilder::<Action>::with_user_event().build();
    let host = Host::new(
        WindowBuilder::new()
            .with_title("QuireHut Browser")
            .with_inner_size(LogicalSize::new(1024, 700))
            .with_min_inner_size(LogicalSize::new(560, 400))
            .build(&events)?,
        root.as_deref(),
    )?;
    let toolbar = host.view(Document::Toolbar, Some(events.create_proxy()))?;
    #[cfg(target_os = "macos")]
    let _menu = menu::install(events.create_proxy())?;
    #[cfg(target_os = "macos")]
    let mut _quit = None;
    let mut tabs = Tabs::default();
    tabs.load_resources(root.as_deref());
    tabs.choices = choices::Choices::new(root.clone());
    let mut kept = groups::Kept::new(root.clone());
    let mut site_prefs = site_prefs::SitePrefs::new(root.clone());
    let mut session_store = session::SessionStore::new(root.clone(), tabs.reopens());
    let mut studio_notice: Option<&'static str> = None;
    let mut library = library::Library::new(root.clone());
    let mut pad = draft::Pad::default();
    let mut restore_pending = false;
    let mut connected = true;
    let mut owner_close = None;
    let mut prepared_revision = None;
    let mut prompt = 0_u64;
    let mut appearance = (ff_broker::Theme::System, ff_broker::Motion::System);
    #[cfg(feature = "project-preview")]
    {
        tabs.readers.first = host.profile_id(None);
    }
    host.layout(&toolbar, &tabs)?;
    listen(events.create_proxy())?;
    let mut started = false;
    let mut pending: Option<(Action, _, &str, bool)> = None;
    #[cfg(feature = "project-preview")]
    let mut quitting: Option<quit::Round> = None;
    #[cfg(feature = "project-preview")]
    let mut exit_after_erase = false;
    // The last question of a page whether it may be left, by tab and number.
    #[cfg(feature = "project-preview")]
    let mut parting: Option<(u64, u64)> = None;
    let proxy = events.create_proxy();
    let live_problem = project::Project::live_problem();
    let mut nav = Navigation::new(live_problem.is_none());
    #[cfg(feature = "project-preview")]
    let mut profile_notice = None;
    let mut editor = editor::Editor::default();
    #[cfg(target_os = "linux")]
    let mut alarm = Alarm::default();
    #[cfg(feature = "project-preview")]
    let site_found = |id, name: String, site: Option<String>| {
        let result = serde_json::json!({"id":profile_id::spell(id),"name":name,"site":site});
        let _ = toolbar.evaluate_script(&format!("window.siteFound?.({result})"));
    };
    #[cfg(feature = "project-preview")]
    let erase_result = |id, worked: bool, busy: bool, studio: bool| {
        let result = serde_json::json!({"id":profile_id::spell(id),"worked":worked,"busy":busy,"studio":studio});
        let _ = toolbar.evaluate_script(&format!("window.eraseResult?.({result})"));
    };
    // Return so that the views are dropped before the host and its profile directory.
    events.run_return(|event, _, flow| {
        if matches!(event, Event::UserEvent(_)) {
            tabs.settle(std::time::Instant::now());
        }
        *flow = tabs.wait_flow();
        #[cfg(target_os = "linux")]
        if matches!(event, Event::RedrawEventsCleared) {
            alarm.set(*flow);
        }
        #[cfg(all(target_os = "linux", feature = "project-preview"))]
        let pane_click = matches!(&event, Event::UserEvent(Action::Pane(_)));
        // The owner must commit the same close request after saving settings.
        let action = match event {
            Event::UserEvent(Action::ReviewClose(id)) if owner_close != Some(id) => return,
            Event::UserEvent(Action::Prepare(id) | Action::ReviewClose(id)) => {
                if tabs.dialog || owner_close.is_some_and(|current| current != id) {
                    close_reply(id, "stay");
                    return;
                }
                owner_close = Some(id);
                // A cancelled launch must still process the toolbar's one ready event.
                if !started { return; }
                host.window.set_minimized(false);
                host.window.set_focus();
                Action::Exit
            }
            Event::UserEvent(Action::CancelClose(id)) if owner_close == Some(id) => {
                #[cfg(feature = "project-preview")]
                if quitting.take().is_some() { tabs.stay(); }
                prepared_revision = None;
                owner_close = None;
                pending = None;
                tabs.dialog = false;
                let _ = toolbar.evaluate_script(&format!("window.cancelDraftClose?.('{prompt}')"));
                let _ = host.layout(&toolbar, &tabs);
                if !started { return; }
                Action::ResourceTick
            }
            Event::UserEvent(Action::Commit(id)) if owner_close == Some(id) => {
                let Some(revision) = prepared_revision.take() else { return };
                if let Err(error) = pad.discard(revision) {
                    pad.show(&toolbar, error, false);
                    close_reply(id, "stay");
                    owner_close = None;
                    tabs.dialog = false;
                    let _ = toolbar.evaluate_script(&format!("window.cancelDraftClose?.('{prompt}')"));
                    let _ = host.layout(&toolbar, &tabs);
                    return;
                }
                close_reply(id, "leaving");
                *flow = ControlFlow::Exit;
                return;
            }
            Event::UserEvent(Action::Commit(_) | Action::CancelClose(_)) => return,
            Event::UserEvent(Action::Disconnected) => {
                // Losing the parent never means the user chose Discard.
                connected = false;
                restore_pending = false;
                let _ = pad.configure(None, false);
                if started {
                    pad.show(&toolbar, "", false);
                    let _ = toolbar.evaluate_script("window.ownerDisconnected?.()");
                }
                if owner_close.take().is_some() {
                    pending = None;
                    prepared_revision = None;
                    let _ = toolbar.evaluate_script(&format!("window.cancelDraftClose?.('{prompt}')"));
                }
                if !started { *flow = ControlFlow::Exit; return; }
                if pending.is_some() { return; }
                tabs.dialog = false;
                #[cfg(feature = "project-preview")]
                if host.erasing() {
                    exit_after_erase = true;
                    return;
                }
                Action::Exit
            }
            // A prepared close can still be cancelled. Release the profile even while edits are frozen.
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::Erased(ticket, worked)) => {
                if let Some(id) = host.finish_data(ticket, DataRequest::Erase) {
                    erase_result(id, worked, false, false);
                    if !worked { exit_after_erase = false; }
                    if exit_after_erase && !host.erasing() {
                        exit_after_erase = false;
                        let _ = proxy.send_event(Action::Exit);
                    }
                }
                return;
            }
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::SiteFound(ticket, name, site)) => {
                if let Some(id) = host.finish_data(ticket, DataRequest::Find) {
                    site_found(id, name, site);
                }
                return;
            }
            _ if prepared_revision.is_some() => return,
            Event::UserEvent(Action::RecoveryOff(id)) => {
                // Only this loop knows that any in-flight checkpoint has finished.
                restore_pending = false;
                tabs.page_recovery_off();
                if pad.configure(None, false).is_ok() {
                    close_reply(id, "applied");
                    if started { pad.show(&toolbar, "", false); }
                }
                if !started { return; }
                Action::ResourceTick
            }
            Event::UserEvent(Action::RecoveryOn) => {
                restore_pending = !started || !editor.enabled || tabs.private();
                if !restore_pending {
                    let result = pad.configure(root.as_deref(), true);
                    pad.show(&toolbar, result.err().unwrap_or_default(), true);
                }
                return;
            }
            Event::UserEvent(Action::MatchDraft(revision, id)) => {
                // The public pad may have become read-only since it matched
                // this record. Remember the match without touching the file.
                pad.reconcile(revision, id);
                return;
            }
            Event::UserEvent(Action::SaveDraft(revision, text)) => {
                let deferred = tabs.private() || !editor.enabled;
                if !deferred {
                    if let Err(error) = pad.save(root.as_deref(), revision, &text) {
                        if pad.unseen() {
                            pad.show(&toolbar, "", true);
                        } else {
                            pad.show(&toolbar, error, false);
                        }
                    }
                }
                pad.report_checkpoint(&toolbar, revision, deferred);
                return;
            }
            Event::UserEvent(Action::Receipt(id, revision, outcome)) => {
                use draft::Receipt;
                let message = match outcome {
                    Receipt::Durable => "Opened in Markdown Studio. A recovery copy is available.",
                    Receipt::Opened => "Opened in Markdown Studio. Save your document before closing.",
                    Receipt::Unconfirmed => "Markdown Studio could not confirm this text. Keep a copy before closing.",
                    Receipt::Closed => "The Studio document closed. Copy your draft or edit it to send again.",
                };
                if pad.receipt(&id, revision, outcome) {
                    let durable = outcome == Receipt::Durable;
                    let opened = durable || outcome == Receipt::Opened;
                    let closed = outcome == Receipt::Closed;
                    let _ = toolbar.evaluate_script(&format!("window.draftReceipt?.({revision},{durable},{},{opened},{closed})", serde_json::json!(message)));
                    return;
                }
                if tabs.page_receipt(&id, revision, outcome).is_none() { return; }
                Action::ResourceTick
            }
            Event::UserEvent(Action::Acknowledge(revision)) => {
                if let Err(error) = pad.acknowledge(revision) { pad.show(&toolbar, error, false); }
                pad.report_checkpoint(&toolbar, revision, false);
                return;
            }
            #[cfg(feature = "project-preview")]
            Event::NewEvents(tao::event::StartCause::ResumeTimeReached { .. }) if quitting.is_some() => Action::Exit,
            Event::NewEvents(tao::event::StartCause::ResumeTimeReached { .. }) => match tabs.next_to_close(std::time::Instant::now()) {
                Some(id) => Action::Reader(readers::Command::Tab("close-tab", id)),
                None => Action::ResourceTick,
            },
            #[cfg(all(target_os = "linux", feature = "project-preview"))]
            Event::UserEvent(Action::Parting(id, asked)) => {
                if !asked { tabs.stop_closing(); }
                if let Some(round) = quitting.as_mut().filter(|round| round.asks(id)) {
                    if asked {
                        round.shown(id);
                    } else {
                        quitting = None;
                        stay(&mut tabs, &mut owner_close);
                    }
                }
                return;
            }
            // A hidden page with unsaved work came to the front, and is asked again there.
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::Reader(readers::Command::Tab("close-tab", id)))
                if quitting.as_ref().is_some_and(|round| round.asks(id)) =>
            {
                if let Some(project) = tabs.readers.slots.iter().find(|t| t.id == id).and_then(|t| t.project.as_ref()) {
                    project.close();
                }
                return;
            }
            // A click in the other pane of a split makes that pane current.
            #[cfg(all(target_os = "linux", feature = "project-preview"))]
            Event::UserEvent(Action::Pane(id)) => {
                if tabs.selected != Some(Page::Web)
                    || !tabs.readers.split_tab().is_some_and(|t| t.id == id)
                    || tabs.dialog
                    || tabs.library_open
                    || tabs.resources
                {
                    return;
                }
                Action::Reader(readers::Command::Tab("select-tab", id))
            }
            #[cfg(all(any(target_os = "linux", windows), feature = "project-preview"))]
            Event::UserEvent(Action::Shortcut(id, key, shift)) => {
                if tabs.selected == Some(Page::Web)
                    && tabs.readers.active().id == id
                    && !tabs.dialog
                    && !tabs.library_open
                    && !tabs.resources
                {
                    #[cfg(target_os = "linux")]
                    if host.fullscreen.take().is_some() && host.layout(&toolbar, &tabs).is_err() {
                        *flow = ControlFlow::Exit;
                        return;
                    }
                    press(&toolbar, &tabs, &key, shift);
                }
                return;
            }
            #[cfg(target_os = "macos")]
            Event::UserEvent(Action::Menu("q", _)) if started => Action::Exit,
            #[cfg(target_os = "macos")]
            Event::UserEvent(Action::Menu("q", _)) => {
                *flow = ControlFlow::Exit;
                return;
            }
            #[cfg(target_os = "macos")]
            Event::UserEvent(Action::Menu(key, shift)) => {
                if !tabs.dialog && !(key == "z" && menu::undo_in_page(shift)) {
                    press(&toolbar, &tabs, key, shift);
                }
                return;
            }
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::Matches(id, count)) => {
                if tabs.selected == Some(Page::Web)
                    && tabs.readers.active().id == id
                    && !tabs.dialog
                    && !tabs.library_open
                    && !tabs.resources
                {
                    let result = serde_json::json!({"id":id.to_string(),"count":count});
                    let _ = toolbar.evaluate_script(&format!("window.findResult?.({result})"));
                }
                return;
            }
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::Find(cmd)) => {
                if tabs.selected == Some(Page::Web) && !tabs.dialog && !tabs.library_open && !tabs.resources {
                    if let Some(project) = &tabs.readers.active().project {
                        project.find(&cmd);
                    }
                }
                return;
            }
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::DownloadChanged(id) | Action::Transfer(id, ..)) => {
                let Some(tab) = tabs.readers.slots.iter().find(|t| t.id == id) else { return };
                let Some(project) = tab.project.as_ref() else {
                    return;
                };
                let current = tabs.readers.active();
                let hidden = (current.private || tab.private) && !(tabs.in_reader() && id == current.id);
                if let Event::UserEvent(Action::Transfer(_, file, step)) = event {
                    if !hidden && !tabs.dialog {
                        project.change_download(file, step);
                    }
                } else {
                    project.acknowledge_download();
                    if !hidden {
                        let update = serde_json::json!({"id":id.to_string(),"downloads":project.downloads(),
                            "canSuspend":tab.can_sleep(current.id, tabs.readers.split)});
                        let _ = toolbar.evaluate_script(&format!("window.downloadChanged?.({update})"));
                    }
                }
                return;
            }
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::Engine(web_engine::Event::Close(view)))
                if quitting.as_ref().is_some_and(|round| round.asks(view.0)) =>
            {
                if let Some(round) = &mut quitting { round.agreed(view.0); }
                Action::Exit
            }
            // A page that closes itself goes the same way as a tab that the person closes.
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::Engine(web_engine::Event::Close(view))) => {
                Action::Reader(readers::Command::Tab("close-tab", view.0))
            }
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::Engine(web_engine::Event::Question { view, id, site, ask })) => {
                use web_engine::{Permission, Question};
                let Some(project) = tabs.readers.slots.iter().find(|t| t.id == view.0).and_then(|t| t.project.as_ref())
                else {
                    return;
                };
                if !tabs.in_view(view.0) {
                    project.answer(id, web_engine::Answer::No);
                    return;
                }
                let (kind, text, preset) = match ask {
                    Question::Alert(text) => ("alert", text, String::new()),
                    Question::Confirm(text) => ("confirm", text, String::new()),
                    Question::Prompt { message, default } => ("prompt", message, default),
                    Question::LeavePage => {
                        parting = Some((view.0, id));
                        if let Some(round) = &mut quitting { round.shown(view.0); }
                        ("leave", String::new(), String::new())
                    }
                    Question::Password { realm } => ("password", realm, String::new()),
                    Question::Permission(Permission::Location) => ("location", String::new(), String::new()),
                    Question::Permission(Permission::Notifications) => ("notifications", String::new(), String::new()),
                    // Camera and microphone stay off.
                    Question::Permission(_) => {
                        project.answer(id, web_engine::Answer::No);
                        return;
                    }
                };
                let asked = serde_json::json!({"tab":view.0.to_string(),"id":id.to_string(),"site":site,"kind":kind,"text":text,"preset":preset});
                // The page stays in view, and the person can answer at once.
                #[cfg(target_os = "linux")]
                if host.fullscreen.take().is_some() {
                    let _ = host.layout(&toolbar, &tabs);
                }
                let _ = toolbar.focus();
                let _ = toolbar.evaluate_script(&format!("window.askPage?.({asked})"));
                return;
            }
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::Answer(id, question, answer)) => {
                let stays = matches!(answer, web_engine::Answer::No) && parting == Some((id, question));
                if stays { tabs.stop_closing(); }
                if stays && quitting.as_ref().is_some_and(|round| round.asks(id)) {
                    quitting = None;
                    stay(&mut tabs, &mut owner_close);
                }
                if let Some(project) = tabs.readers.slots.iter().find(|t| t.id == id).and_then(|t| t.project.as_ref()) {
                    project.answer(question, answer);
                    if tabs.selected == Some(Page::Web) && tabs.readers.active().id == id {
                        project.focus_content();
                    }
                }
                return;
            }
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::PageChanged(id)) => {
                let Some(t) = tabs.readers.slots.iter().find(|t| t.id == id) else {
                    return;
                };
                let Some(project) = &t.project else { return };
                let status = project.status();
                let visited = project.changed(&status);
                tabs.readers.turn(id, visited);
                if visited {
                    let site = status.url.as_ref().and_then(site_prefs::normalized_host);
                    let tab = tabs.readers.slots.iter_mut().find(|t| t.id == id && !t.private && !t.local_project());
                    if let (Some(site), Some(tab)) = (site, tab) {
                        let zoom = site_prefs.zoom(&site);
                        tab.arrive(site, zoom);
                    }
                }
                let Some(t) = tabs.readers.slots.iter().find(|t| t.id == id) else {
                    return;
                };
                let Some(project) = &t.project else { return };
                let title = Some(status.title.as_str()).filter(|title| !title.trim().is_empty());
                let origin = project.origin();
                let private_pane = t.private && tabs.selected == Some(Page::Web) && tabs.readers.split == Some(id);
                let visible = project.live() && (!t.private || private_pane || (tabs.in_reader() && tabs.readers.active().id == id));
                let can_suspend = t.can_sleep(tabs.readers.active().id, tabs.readers.split);
                if visited && !t.private && project.live() && project.arrived() && status.failure.is_none() {
                    if let Some(url) = &status.url {
                        library.select(host.profile_id(t.profile));
                        library.visit(url);
                    }
                }
                if visited {
                    session_store.save(&tabs);
                }
                if editor.source.is_some()
                    && id == tabs.readers.active().id
                    && (status.failure.is_some() || status.loading || status.url != editor.source)
                {
                    project.finish_site_selection(0, None, proxy.clone());
                    editor.reset(&toolbar);
                    tabs.reveal();
                    let _ = host.layout(&toolbar, &tabs);
                }
                // A redirect can finish behind a question. Keep the address current even if the person cancels.
                if tabs.selected != Some(Page::Web) || tabs.readers.active().id != id || tabs.library_open || tabs.resources {
                    if visible {
                        let update = if private_pane {
                            serde_json::json!({"id":id.to_string(),"origin":origin})
                        } else {
                            serde_json::json!({"id":id.to_string(),"origin":origin,"title":title,"audible":status.playing,"failed":status.failure.is_some(),"groups":tabs.readers.describe_groups(),"canSuspend":can_suspend})
                        };
                        let _ = toolbar.evaluate_script(&format!("window.updateTab?.({update})"));
                    }
                    return;
                }
                host.window.set_title(&tabs.title(false));
                let mut update = serde_json::json!({"id":id.to_string(),"title":title,"audible":status.playing,"failed":status.failure.is_some(),"nav":nav.snapshot(&tabs),"zoom":tabs.readers.active().zoom,"saved": !tabs.private() && library.saved(status.url.as_ref()),"sitePrefs":site_prefs.snapshot_for(status.url.as_ref(), tabs.private()),"awake":tabs.choices.awake_sites(status.url.as_ref(), tabs.private()),"groups":tabs.readers.describe_groups()});
                if connected {
                    tabs.studio_snapshot(&mut update);
                }
                let _ = toolbar.evaluate_script(&format!("window.updatePage?.({update})"));
                return;
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } | Event::UserEvent(Action::Exit) if started => Action::Exit,
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            }
            | Event::UserEvent(Action::Exit) => {
                *flow = ControlFlow::Exit;
                return;
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                let _ = host.layout(&toolbar, &tabs);
                return;
            }
            Event::UserEvent(Action::ReturnToApp) => {
                use std::io::Write;
                let _ = writeln!(std::io::stdout().lock(), "return-to-app");
                return;
            }
            #[cfg(all(target_os = "linux", feature = "project-preview"))]
            Event::UserEvent(Action::Fullscreen(id, enter)) => {
                if enter && tabs.readers.active().id == id || !enter && host.fullscreen.get() == Some(id) {
                    host.fullscreen.set(enter.then_some(id));
                    let _ = host.layout(&toolbar, &tabs);
                }
                return;
            }
            Event::UserEvent(Action::Overlay(open)) => {
                host.overlay.set(open);
                if !open { host.panel.set(None); }
                let _ = host.layout(&toolbar, &tabs);
                return;
            }
            Event::UserEvent(Action::Panel(panel)) => {
                host.panel.set(Some(panel));
                let _ = host.layout(&toolbar, &tabs);
                return;
            }
            // The toolbar reports its own height after drawing. Drawing it again
            // here would clear the notice that made it grow.
            Event::UserEvent(Action::ChromeHeight(height)) => {
                host.chrome.set(height);
                let _ = host.layout(&toolbar, &tabs);
                return;
            }
            Event::UserEvent(Action::ChromeSide(width)) => {
                host.side.set(width);
                let _ = host.layout(&toolbar, &tabs);
                return;
            }
            Event::UserEvent(Action::SplitRatio(part)) => {
                host.ratio.set(part);
                let _ = host.layout(&toolbar, &tabs);
                return;
            }
            Event::UserEvent(Action::Edited(role, dirty)) => {
                if tabs.view(role).is_some() {
                    tabs.dirty[role as usize] = dirty;
                }
                return;
            }
            Event::UserEvent(Action::AskingDraft(reply) | Action::KeepDraft(reply) | Action::DiscardDraft(reply, _))
                if reply != prompt || pending.is_none() => return,
            Event::UserEvent(Action::AskingDraft(_)) => {
                if let Some(id) = owner_close { close_reply(id, "asking"); }
                return;
            }
            Event::UserEvent(Action::KeepDraft(_)) => {
                if let Some(id) = owner_close.take() { close_reply(id, "stay"); }
                pending = None;
                tabs.dialog = false;
                tabs.stop_closing();
                // A page that already agreed to close is asked again the next time.
                #[cfg(feature = "project-preview")]
                tabs.stay();
                let _ = host.layout(&toolbar, &tabs);
                // A Studio reply may have settled while the question was in front.
                Action::ResourceTick
            }
            Event::UserEvent(action) => action,
            _ => return,
        };
        let action = if let Action::DiscardDraft(_, revision) = action {
            let Some((confirmed, target, mode, warned)) = pending.take() else { return };
            tabs.dialog = false;
            // Permission covers the page and the risks named in this question only.
            let new_download = matches!(tabs.prompt(&confirmed), Some("download" | "downloads"))
                && !matches!(mode, "download" | "downloads");
            if target != confirmed.sleep_target(&tabs) || (!warned && tabs.discards_page(&confirmed)) || new_download {
                if let Some(id) = owner_close.take() { close_reply(id, "stay"); }
                tabs.stop_closing();
                #[cfg(feature = "project-preview")]
                tabs.stay();
                let _ = toolbar.evaluate_script(&format!("window.cancelDraftClose?.('{prompt}')"));
                let _ = host.layout(&toolbar, &tabs);
                let _ = proxy.send_event(Action::ResourceTick);
                return;
            }
            if matches!(confirmed, Action::Exit) {
                if let Some(id) = owner_close {
                    tabs.dialog = true;
                    prepared_revision = Some(revision);
                    close_reply(id, "clear");
                    return;
                }
                if let Err(error) = pad.discard(revision) {
                    pad.show(&toolbar, error, false);
                    let _ = host.layout(&toolbar, &tabs);
                    return;
                }
                *flow = ControlFlow::Exit;
                return;
            }
            // Giving up a download does not give up what the person typed into the page.
            #[cfg(feature = "project-preview")]
            if let Some(project) = tabs.closes(&confirmed).filter(|_| !matches!(mode, "site" | "studio")) {
                project.stop_downloads();
                // The page comes back into view, because it may ask something now.
                let _ = host.layout(&toolbar, &tabs);
                match project.close() {
                    web_engine::Closing::Free => {}
                    web_engine::Closing::Silent => {
                        let _ = proxy.send_event(confirmed);
                        return;
                    }
                    _ => return,
                }
            }
            if warned { tabs.discard_page(&confirmed); }
            confirmed
        } else {
            if tabs.dialog
                && !matches!(
                    action,
                    Action::Writing(editor::Event::Enable(..) | editor::Event::Loaded(_) | editor::Event::Result(..))
                        | Action::PageText(..)
                        | Action::Memory(_)
                )
            {
                return;
            }
            if matches!(action, Action::Exit) {
                tabs.stop_closing();
            }
            #[cfg(feature = "project-preview")]
            if matches!(action, Action::Exit) {
                // WebKit may still be finding the records. Exiting now would cancel their removal.
                if host.erasing() {
                    quitting = None;
                    stay(&mut tabs, &mut owner_close);
                    return;
                }
                let now = std::time::Instant::now();
                match quitting.get_or_insert_with(|| quit::Round::new(&tabs)).step(&tabs, now) {
                    quit::Quit::Waits => {
                        tabs.remind = Some(now + quit::REMIND);
                        *flow = tabs.wait_flow();
                        if let Some(id) = owner_close { close_reply(id, "asking"); }
                        return;
                    }
                    quit::Quit::Stays => {
                        quitting = None;
                        stay(&mut tabs, &mut owner_close);
                        return;
                    }
                    quit::Quit::Clear { silent } => {
                        quitting = None;
                        tabs.stay();
                        tabs.silent = silent;
                    }
                }
            }
            let mode = tabs.prompt(&action);
            #[cfg(feature = "project-preview")]
            let mode = match tabs.closes(&action).filter(|_| matches!(mode, None | Some("studio"))).map(project::Project::close) {
                None | Some(web_engine::Closing::Free) => mode,
                Some(web_engine::Closing::Silent) => Some("site"),
                Some(_) => return,
            };
            if let Some(mode) = mode {
                // A tab question must not take over the window's pending close prompt.
                #[cfg(feature = "project-preview")]
                if quitting.is_some() && !matches!(action, Action::Exit) { return; }
                let unfinished = tabs.discards_page(&action);
                let target = action.sleep_target(&tabs);
                let session = match &action {
                    Action::Reader(readers::Command::Tab("suspend-tab", _)) => {
                        let Some((_, url)) = &target else { return };
                        url.origin().ascii_serialization()
                    }
                    Action::Reader(readers::Command::Tab("reset-tab", id)) => {
                        let Some(tab) = tabs.readers.slots.iter().find(|t| t.id == *id) else { return };
                        let Some(project) = &tab.project else { return };
                        format!("Session {id} · {}", project.origin())
                    }
                    _ => String::new(),
                };
                tabs.dialog = true;
                prompt += 1;
                // A focused page cannot deliver Tab or Escape to the toolbar's dialog.
                if host.layout(&toolbar, &tabs).is_err()
                    || toolbar.focus().is_err()
                    || toolbar
                        .evaluate_script(&format!(
                            "window.checkDraft('{mode}', {}, '{prompt}', {}, {unfinished})",
                            serde_json::json!(session),
                            owner_close.is_some() && matches!(action, Action::Exit)
                        ))
                        .is_err()
                {
                    if let Some(id) = owner_close.take() { close_reply(id, "stay"); }
                    tabs.dialog = false;
                    let _ = host.layout(&toolbar, &tabs);
                } else {
                    pending = Some((action, target, mode, unfinished));
                }
                return;
            }
            // Only a matching confirmation may reach the destructive handler.
            if matches!(action, Action::Reader(readers::Command::Tab("reset-tab", _))) {
                return;
            }
            action
        };
        #[cfg(feature = "project-preview")]
        if matches!(&action, Action::Navigate(Request::Link(..))) && editor.target.is_some() {
            return;
        }
        if matches!(&action,Action::Navigate(req) if nav.stale(req,&tabs)) {
            return;
        }
        let mut failed = false;
        #[cfg(feature = "project-preview")]
        let mut to_page = false;
        #[cfg(not(feature = "project-preview"))]
        let to_page = false;
        let mut library_notice = None;
        let resource_update = matches!(action, Action::ResourceTick | Action::Memory(_) | Action::PageText(..));
        let ready = matches!(action, Action::Ready);
        let reset_editor = !resource_update && !matches!(action,
            Action::Writing(_) | Action::SendDraft(..) | Action::ShowDraft(_) | Action::Focus | Action::Ready | Action::Appearance(_));
        let restore_focus = matches!(action, Action::Writing(editor::Event::Finish(_)));
        #[cfg(feature = "project-preview")]
        let restore_focus = restore_focus || matches!(action, Action::Writing(editor::Event::Applied(_, true)))
;
        #[cfg(feature = "project-preview")]
        if editor.source.is_some() && (matches!(action, Action::Writing(editor::Event::Enable(false, _))) || reset_editor)
        {
            if let Some(project) = &tabs.readers.active().project {
                project.finish_site_selection(0, None, proxy.clone());
            }
        }
        if reset_editor {
            editor.reset(&toolbar);
        }
        // The tabs of a kept group close one by one. What was said about them stays until the person goes on.
        let closes = matches!(action, Action::Reader(readers::Command::Tab("close-tab", _)));
        if matches!(action, Action::Navigate(_) | Action::Reader(_)) && !closes {
            kept.note = None;
        }
        let interrupts = match &action {
            Action::Reader(readers::Command::Tab(op, id)) => {
                matches!(*op, "select-tab" | "wake-tab" | "duplicate-tab")
                    || (matches!(*op, "close-tab" | "reset-tab") && tabs.in_reader() && tabs.readers.active().id == *id)
            }
            Action::Close(p) => tabs.selected == Some(*p),
            Action::Reader(readers::Command::Group(command)) => matches!(command, groups::Command::Open(_)),
            Action::Reader(
                readers::Command::Resources(_)
                | readers::Command::Label(..)
                | readers::Command::Choice(_)
                | readers::Command::MuteAll,
            ) => false,
            Action::Reader(_) | Action::Open(_) | Action::Resources | Action::Reload => true,
            _ => false,
        };
        if interrupts {
            if nav.reviewing() && tabs.selected.is_none() && !tabs.resources && !tabs.library_open {
                tabs.reveal();
            }
            nav.cancel();
        }
        match action {
            Action::ResourceTick => {
                let now = std::time::Instant::now();
                studio_notice = tabs.expire(now);
                tabs.rest(now);
            }
            Action::Memory(value) => tabs.accept_memory(value),
            #[cfg(feature = "project-preview")]
            Action::Move(project::Movement::Export(_)) if !tabs.can_export() => return,
            Action::Move(step) => {
                if tabs.selected == Some(Page::Web) {
                    if let Some(project) = &tabs.readers.active().project {
                        project.navigate(step);
                    }
                }
                return;
            }
            #[cfg(feature = "project-preview")]
            Action::Quiet(id) => {
                if let Some(project) = tabs.readers.slots.iter().find(|t| t.id == id).and_then(|t| t.project.as_ref()) {
                    project.quiet();
                }
                return;
            }
            #[cfg(feature = "project-preview")]
            Action::NewIn(id) => {
                tabs.start(false);
                tabs.readers.active_mut().profile = Some(id);
            }
            #[cfg(feature = "project-preview")]
            Action::AddProfile(name, colour) => match host.add_profile(&name, colour) {
                Ok(id) => {
                    tabs.start(false);
                    tabs.readers.active_mut().profile = Some(id);
                }
                Err(why) => profile_notice = Some(why),
            },
            #[cfg(feature = "project-preview")]
            Action::SiteData(id) => {
                let tab = tabs.readers.active();
                if tab.private || tab.local_project() || tab.profile.map_or_else(|| !host.first_profile(id), |p| p != id) {
                    return;
                }
                let Some(name) = tab.url().and_then(|url| url.domain().map(str::to_owned)) else { return };
                let Ok((ticket, session)) = host.begin_data(id, DataRequest::Find) else {
                    site_found(id, name, None);
                    return;
                };
                let channel = proxy.clone();
                backend::active().site_data(session, &host.data, name.clone(), Box::new(move |site| {
                    let _ = channel.send_event(Action::SiteFound(ticket, name, site));
                }));
            }
            #[cfg(feature = "project-preview")]
            Action::SiteFound(..) | Action::Erased(..) => return,
            #[cfg(feature = "project-preview")]
            Action::EraseProfile(id, _) if tabs.downloads_into(id, host.first_profile(id)) => {
                erase_result(id, false, true, false);
            }
            #[cfg(feature = "project-preview")]
            Action::EraseProfile(id, _) if tabs.sending_from(id, host.first_profile(id)) => {
                erase_result(id, false, false, true);
            }
            #[cfg(feature = "project-preview")]
            Action::EraseProfile(id, scope) => {
                let Ok((ticket, session)) = host.begin_data(id, DataRequest::Erase) else {
                    erase_result(id, false, false, false);
                    return;
                };
                tabs.sleep_profile(id, host.first_profile(id));
                // Everything that the profile keeps goes, and so do its closed tabs.
                let mut complete = true;
                if scope.whole_profile() {
                    tabs.readers.forget_profile(id);
                    // Why groups stay is still there when the result comes.
                    kept.note = kept.erase(id).err().map(String::from);
                    complete = kept.note.is_none();
                }
                let channel = proxy.clone();
                backend::active().erase(session, &host.data, scope, Box::new(move |worked| {
                    let _ = channel.send_event(Action::Erased(ticket, worked && complete));
                }));
            }
            #[cfg(feature = "project-preview")]
            Action::Engine(web_engine::Event::Popup { opener, view, background, .. }) => {
                nav.cancel();
                if !tabs.adopt(opener.0, view.0, background) {
                    return;
                }
                to_page = !background;
            }
            #[cfg(feature = "project-preview")]
            Action::Engine(_) | Action::Answer(..) => return,
            #[cfg(feature = "project-preview")]
            Action::DownloadChanged(_)
            | Action::Transfer(..)
            | Action::PageChanged(_)
            | Action::Matches(..)
            | Action::Find(_) => return,
            #[cfg(all(any(target_os = "linux", windows), feature = "project-preview"))]
            Action::Shortcut(..) => return,
            #[cfg(all(target_os = "linux", feature = "project-preview"))]
            Action::Pane(_) | Action::Parting(..) | Action::Fullscreen(..) => return,
            #[cfg(target_os = "macos")]
            Action::Menu(..) => return,
            Action::Writing(editor::Event::Generate(_))
                if tabs.library_open
                    || (editor.target.is_none() && (tabs.private() || tabs.readers.active().project.is_some())) =>
            {
                return
            }
            Action::Writing(event) => {
                if !editor.handle(event, &mut tabs, &toolbar, &proxy) {
                    return;
                }
            }
            Action::Navigate(req) => {
                nav.handle(req, &mut tabs, &host, &proxy);
            }
            Action::Reader(readers::Command::Tab("reset-tab", id)) => tabs.reset_session(id),
            Action::Reader(readers::Command::RestoreSession) => {
                if !tabs.private() {
                    if let Some(url) = session_store
                        .take_previous()
                        .and_then(|saved| tabs.restore_session(saved))
                    {
                        // Counted while every tab still sleeps. The one in front opens its website next.
                        session_store.save(&tabs);
                        nav.revisit(url, &mut tabs);
                    }
                }
            }
            Action::Reader(readers::Command::DismissSession) => {
                if !tabs.private() {
                    session_store.dismiss();
                }
            }
            Action::Reader(readers::Command::Group(command)) => {
                // The file names the profile, so the list of profiles has to be there first.
                #[cfg(feature = "project-preview")]
                if matches!(command, groups::Command::Keep(_)) && !tabs.private() {
                    library_notice = host.keep_profiles().err();
                }
                if library_notice.is_none() {
                    match tabs.group(command, &mut kept) {
                        Ok(Some(url)) => nav.revisit(url, &mut tabs),
                        Ok(None) => {}
                        Err(why) => library_notice = Some(why),
                    }
                }
            }
            Action::Reader(cmd) => {
                let active = tabs.readers.active();
                let ordinary = !active.private && !active.local_project();
                #[cfg(feature = "project-preview")]
                if ordinary {
                    library.select(host.profile_id(active.profile));
                    if matches!(&cmd, readers::Command::Saved(key) if key == "history-keep") {
                        library_notice = host.keep_profiles().err();
                    }
                }
                let forget = ordinary
                    && matches!(&cmd, readers::Command::Saved(key) if key == "clear-history");
                #[cfg(all(target_os = "linux", feature = "project-preview"))]
                let previous = tabs.readers.active().id;
                #[cfg(feature = "project-preview")]
                let zoomed = matches!(cmd, readers::Command::Zoom(_)) && tabs.selected == Some(Page::Web);
                if library_notice.is_none() {
                    library_notice = nav.controls(cmd, &mut tabs, &mut library).err().or(library.note.take());
                }
                #[cfg(feature = "project-preview")]
                if zoomed {
                    let tab = tabs.readers.active();
                    let zoom = tab.zoom;
                    let site = tab.url().as_ref().and_then(site_prefs::normalized_host).filter(|site| tab.zooms_with(site));
                    if let Some(site) = site {
                        let _ = site_prefs.set_zoom(&site, zoom);
                        for other in tabs.readers.slots.iter_mut().filter(|t| t.zooms_with(&site)) {
                            other.set_zoom(zoom);
                        }
                    }
                }
                // Only the active page can forward keys. A pane click already
                // put focus in the right place, including inside an editor.
                #[cfg(all(target_os = "linux", feature = "project-preview"))]
                if !pane_click && tabs.readers.active().id != previous {
                    to_page = tabs.selected == Some(Page::Web) && tabs.readers.active().project.is_some();
                    if !to_page {
                        let _ = toolbar.focus();
                    }
                }
                if forget && library_notice.is_none() {
                    session_store.forget();
                }
                session_store.enable(tabs.reopens());
            }
            Action::Reload if tabs.selected == Some(Page::Web) => nav.reload(&mut tabs),
            Action::Open(p) => {
                failed = tabs
                    .select(p, || host.view(Document::Fixture(p), Some(proxy.clone())))
                    .is_err()
            }
            Action::Close(p) => tabs.close(p),
            #[cfg(target_os = "linux")]
            Action::Reload if matches!(tabs.selected, Some(Page::Admin | Page::Student)) => {
                if let Some(role) = tabs.selected {
                    if let Some(view) = &tabs.views[role as usize] {
                        campus(view, role);
                        tabs.dirty[role as usize] = false;
                    }
                }
            }
            Action::Reload => {
                if let Some(view) = tabs.selected.and_then(|p| tabs.view(p)) {
                    failed = view.reload().is_err();
                    if !failed {
                        if let Some(flag) = tabs.selected.and_then(|p| tabs.dirty.get_mut(p as usize)) {
                            *flag = false;
                        }
                    }
                }
            }
            Action::Resources => {
                tabs.library_open = false;
                tabs.resources = !tabs.resources;
            }
            Action::Protect => tabs.keep_guide = !tabs.keep_guide,
            Action::Unload => tabs.unload(),
            Action::FocusPage => {
                if !tabs.dialog && !tabs.resources && !tabs.library_open && !nav.reviewing() {
                    if let Some(view) = tabs.selected.and_then(|page| tabs.view(page)) {
                        let _ = view.focus();
                    }
                    #[cfg(feature = "project-preview")]
                    if tabs.selected == Some(Page::Web) {
                        if let Some(project) = &tabs.readers.active().project {
                            project.focus_content();
                        }
                    }
                }
                return;
            }
            Action::Focus => {
                host.window.set_minimized(false);
                host.window.set_focus();
                return;
            }
            Action::Appearance(next) => appearance = next,
            Action::AlwaysExternal(host, enabled) => {
                if !tabs.private() {
                    let _ = site_prefs.set_always_external(&host, enabled);
                }
            }
            Action::ForgetDarken(host) => {
                if !tabs.private() {
                    let _ = site_prefs.set_darkened(&host, false);
                }
            }
            Action::ResetSitePrefs(host) => {
                tabs.choose(&choices::Choice::Awake(host.clone(), false));
                if !tabs.private() && site_prefs.clear_host(&host).is_ok() {
                    #[cfg(feature = "project-preview")]
                    for tab in tabs.readers.slots.iter_mut().filter(|t| t.zooms_with(&host)) {
                        tab.set_zoom(100);
                    }
                }
            }
            Action::ClearSitePrefs => {
                tabs.choose(&choices::Choice::ForgetAwake);
                if !tabs.private() && site_prefs.clear_all().is_ok() {
                    #[cfg(feature = "project-preview")]
                    for tab in &mut tabs.readers.slots {
                        if !tab.private && !tab.local_project() {
                            tab.set_zoom(100);
                        }
                    }
                }
            }
            Action::ToggleDarken => {
                if !tabs.private() {
                    let active_url = tabs
                        .readers
                        .active()
                        .project
                        .as_ref()
                        .and_then(|p| p.status().url)
                        .or_else(|| tabs.readers.active().url());
                    if let Some(host) = active_url.as_ref().and_then(site_prefs::normalized_host) {
                        let _ = site_prefs.toggle_darkened(&host);
                    }
                }
            }
            // A private page must not end up in the recovery files of the Studio.
            Action::SendPage(id, document, show) => {
                if !connected || tabs.private() { return; }
                match tabs.send_page(id, document, show) {
                    Ok(studio::Step::Read(url)) => {
                        let channel = proxy.clone();
                        if let Some(project) = &tabs.readers.active().project {
                            project.source(Box::new(move |source| {
                                studio::convert(url, source, move |text| {
                                    let _ = channel.send_event(Action::PageText(id, document, text));
                                });
                            }));
                        }
                    }
                    Ok(studio::Step::Write(frame)) => studio_notice = hand_over(&frame, show, tabs.readers.active_mut()),
                    Err(why) => studio_notice = Some(why),
                }
            }
            Action::PageText(id, document, text) => {
                match tabs.page_text(id, document, text) {
                    Some(Ok(frame)) => {
                        if let Some(tab) = tabs.readers.slots.iter_mut().find(|t| t.id == id).filter(|_| connected) {
                            studio_notice = hand_over(&frame, false, tab);
                        }
                    }
                    Some(Err(why)) => studio_notice = Some(why),
                    None => return,
                }
            }
            action @ (Action::SendDraft(..) | Action::ShowDraft(_)) => {
                if !connected || tabs.private() { return; }
                let show = matches!(action, Action::ShowDraft(_));
                let (Action::SendDraft(revision, _) | Action::ShowDraft(revision)) = action else { return };
                // Only a confirmed transfer can be shown. The broker verifies its
                // original bytes and refuses a closed session rather than recreating it.
                let frame = match action {
                    Action::SendDraft(revision, text) if editor.enabled => pad.send(revision, &text),
                    Action::ShowDraft(revision) if editor.enabled => pad.show_sent(revision),
                    _ => Err("Turn on the Writing Assistant first."),
                };
                if let Err(reason) = frame.and_then(|frame| write_frame(&frame, show)) {
                    let _ = toolbar.evaluate_script(&format!("window.draftReceipt?.({revision},false,{},false)", serde_json::json!(reason)));
                }
                return;
            }
            Action::ChromeHeight(_) | Action::ChromeSide(_) | Action::SplitRatio(_) | Action::Overlay(_) | Action::Panel(_) | Action::ReturnToApp | Action::Edited(..) | Action::Ready | Action::Exit
            | Action::KeepDraft(_) | Action::DiscardDraft(..) | Action::AskingDraft(_)
            | Action::RecoveryOn | Action::RecoveryOff(_) | Action::Prepare(_) | Action::ReviewClose(_) | Action::Commit(_) | Action::CancelClose(_) | Action::Disconnected
            | Action::SaveDraft(..) | Action::MatchDraft(..) | Action::Receipt(..) | Action::Acknowledge(_) => {}
        }
        let remembers = !tabs.private();
        // The saved choice for a site holds however its review began.
        if let Some(url) = nav.pending_url() {
            let external = remembers && site_prefs.is_always_external(url);
            nav.remember(external, tabs.readers.active());
        }
        let opened = nav.open_next(&mut tabs, &host, &proxy, |url| remembers && site_prefs.is_always_external(url));
        nav.open_beside(&mut tabs, &host, &proxy, |url| remembers && site_prefs.is_always_external(url));
        let restore_focus = restore_focus || opened || to_page;
        if let Some(project) = &tabs.readers.active().project {
            project.enable_writing(editor.enabled && !tabs.private() && editor.target.is_none() && !tabs.dialog);
        }
        tabs.update_resources(&proxy);
        tabs.settle(std::time::Instant::now());
        *flow = tabs.wait_flow();
        if !resource_update && host.layout(&toolbar, &tabs).is_err() {
            *flow = ControlFlow::Exit;
            return;
        }
        host.window.set_title(&tabs.title(nav.local_allowed(&tabs)));
        let mut snapshot = tabs.snapshot();
        tabs.resource_snapshot(&mut snapshot);
        snapshot["examples"] = cfg!(feature = "browser-fixtures").into();
        snapshot["theme"] = serde_json::json!(tabs.browser_theme(appearance.0));
        snapshot["motion"] = serde_json::json!(appearance.1);
        let active_web_url = if tabs.selected == Some(Page::Web) {
            tabs.readers
                .active()
                .project
                .as_ref()
                .and_then(|p| p.status().url)
        } else {
            nav.pending_url().cloned()
        };
        if tabs.selected == Some(Page::Web) {
            for tab in [Some(tabs.readers.active()), tabs.readers.split_tab()].into_iter().flatten() {
                let allowed = appearance.0 != ff_broker::Theme::Contrast && !tab.private;
                if let Some(project) = &tab.project {
                    project.darken(if allowed { site_prefs.darkened_hosts() } else { &[] });
                }
            }
        }
        if !resource_update && !ready {
            session_store.save(&tabs);
        }
        snapshot["sitePrefs"] = site_prefs.snapshot_for(active_web_url.as_ref(), tabs.private());
        tabs.choices.describe(active_web_url.as_ref(), tabs.private(), &mut snapshot);
        snapshot["canSleep"] = (choices::CAN_SLEEP && live_problem.is_none()).into();
        snapshot["splitRatio"] = host.ratio.get().into();
        snapshot["keptGroups"] = kept.describe(&tabs);
        snapshot["session"] = session_store.snapshot(tabs.private());
        snapshot["split"] = tabs.readers.split_tab().map(|t| t.id.to_string()).into();
        snapshot["splitLeft"] = tabs.readers.panes().map(|(left, _)| left.id.to_string()).into();
        if connected {
            tabs.studio_snapshot(&mut snapshot);
        }
        snapshot["live"] = live_problem.is_none().into();
        snapshot["liveReason"] = live_problem.into();
        snapshot["overPage"] = window::OVER_PAGE.into();
        #[cfg(feature = "project-preview")]
        if live_problem.is_none() {
            host.describe_profiles(tabs.readers.active().profile, &mut snapshot);
            if let Some(why) = profile_notice.take() {
                snapshot["profileNotice"] = why.into();
            }
        }
        if let Some(note) = studio_notice.take() {
            snapshot["studioNotice"] = note.into();
        }
        // The drawing that follows the first one would clear it.
        if let Some(note) = started.then(|| session_store.take_notice()).flatten() {
            snapshot["sessionNotice"] = note.into();
        }
        if let Some(note) = library_notice.map(String::from).or_else(|| kept.note.clone()) {
            snapshot["libraryNotice"] = note.into();
        }
        if resource_update {
            let _ = toolbar.evaluate_script(&format!("window.updateResources?.({snapshot})"));
            return;
        }
        if let Some(page) = editor.target {
            // Show the source role and its trusted address behind the review.
            snapshot["active"] = page.name().into();
            snapshot["readers"] = tabs.readers.describe(page == Page::Web).into();
        }
        snapshot["nav"] = nav.snapshot(&tabs);
        if editor.target == Some(Page::Web) {
            snapshot["nav"]["current"] = tabs.readers.active().project.as_ref().map(|p| p.origin()).into();
        }
        let private = tabs.private() && editor.target.is_none();
        let active = tabs.readers.active();
        snapshot["library"] = if active.private || active.local_project() {
            serde_json::json!({"bookmarks":[],"history":[],"available":false,"saved":false,"recording":false,"hidden":true})
        } else {
            #[cfg(feature = "project-preview")]
            let profile = host.profile_id(active.profile);
            #[cfg(not(feature = "project-preview"))]
            let profile = active.profile;
            // A long history takes a moment to read. The window can be typed in before that.
            if started {
                library.select(profile);
            }
            let mut view = library.snapshot(active.url().filter(|_| tabs.selected == Some(Page::Web)).as_ref());
            if tabs.library_open {
                view["history"] = library.full_history();
            }
            view
        };
        snapshot["siteSelection"] = (editor.target == Some(Page::Web)).into();
        snapshot["writing"] = (editor.enabled && !private).into();
        snapshot["ollama"] = (editor.enabled && !private).into();
        if toolbar
            .evaluate_script(&format!("render({snapshot}, {failed})"))
            .is_err()
        {
            *flow = ControlFlow::Exit;
        } else if let Some(selection) = editor.selection.take() {
            let _ = toolbar.focus();
            let _ = toolbar.evaluate_script(&format!("window.rewriteSelection({selection})"));
        } else if restore_focus {
            #[cfg(feature = "project-preview")]
            if tabs.selected == Some(Page::Web) {
                if let Some(project) = &tabs.readers.active().project {
                    project.focus_content();
                }
            }
            if let Some(view) = tabs.selected.and_then(|page| tabs.view(page)) {
                let _ = view.focus();
                let _ = view.evaluate_script("document.getElementById('draft')?.focus()");
            }
        } else if !started && ready {
            started = true;
            #[cfg(target_os = "macos")]
            {
                _quit = Some(menu::catch_quit(proxy.clone()));
            }
            println!("ready");
            // Draws once more, now with the history.
            let _ = proxy.send_event(Action::Ready);
            if let Some(id) = owner_close {
                let _ = proxy.send_event(Action::ReviewClose(id));
            }
        }
        // Deliver the record after rendering the first eligible tab, never
        // into a Private tab or a disabled Writing Assistant.
        if restore_pending && started && editor.enabled && !tabs.private() {
            restore_pending = false;
            let result = pad.configure(root.as_deref(), true);
            pad.show(&toolbar, result.err().unwrap_or_default(), true);
        }
    });
    nav.cancel();
    Ok(())
}
