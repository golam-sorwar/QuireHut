//! System webviews in a separate process. Only the trusted toolbar receives IPC.
//! Reader stays inert. The optional native backend has no desktop bridge.
mod actions;
mod address;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod attachments;
mod backend;
pub(crate) use backend::reader_available;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod download_file;
#[cfg(feature = "project-preview")]
mod download_item;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod downloads;
mod draft;
mod editor;
#[cfg(target_os = "linux")]
mod keys_gtk;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod leave;
mod library;
#[cfg(any(test, all(target_os = "linux", feature = "project-preview")))]
mod link;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod link_gtk;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod local_proxy;
#[cfg(any(test, target_os = "macos"))]
mod menu;
mod navigation;
#[cfg(feature = "project-preview")]
mod profiles;
mod project;
mod public_proxy;
mod reader;
mod readers;
mod resources;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod selection;
mod session;
mod site_prefs;
mod tabs;
mod window;
use actions::{listen, Action};
use navigation::{Navigation, Request};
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
#[cfg(any(target_os = "linux", target_os = "macos", feature = "project-preview"))]
use window::press;
use window::{Document, Host};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn close_reply(id: u64, state: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout().lock(), "close:{id}:{state}");
}

pub fn run(root: Option<std::path::PathBuf>) -> Result<()> {
    if !reader_available() {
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
    host.layout(&toolbar, &tabs)?;
    listen(events.create_proxy())?;
    let mut started = false;
    let mut pending: Option<Action> = None;
    let proxy = events.create_proxy();
    let mut nav = Navigation::new(project::Project::live_possible());
    let mut editor = editor::Editor::default();
    // Return so that the views are dropped before the host and its profile directory.
    events.run_return(|event, _, flow| {
        *flow = tabs.wait_flow();
        #[cfg(target_os = "linux")]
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
                Action::Exit
            }
            _ if prepared_revision.is_some() => return,
            Event::UserEvent(Action::RecoveryOff(id)) => {
                // Only this loop knows that any in-flight checkpoint has finished.
                restore_pending = false;
                tabs.article_recovery_off();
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
                if tabs.article_receipt(&id, revision, outcome).is_none() { return; }
                Action::ResourceTick
            }
            Event::UserEvent(Action::Acknowledge(revision)) => {
                if let Err(error) = pad.acknowledge(revision) { pad.show(&toolbar, error, false); }
                pad.report_checkpoint(&toolbar, revision, false);
                return;
            }
            Event::NewEvents(tao::event::StartCause::ResumeTimeReached { .. }) => Action::ResourceTick,
            // A click in the other pane of a split makes that pane current.
            #[cfg(target_os = "linux")]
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
            #[cfg(any(target_os = "linux", all(windows, feature = "project-preview")))]
            Event::UserEvent(Action::Shortcut(id, key, shift)) => {
                if tabs.selected == Some(Page::Web)
                    && tabs.readers.active().id == id
                    && !tabs.dialog
                    && !tabs.library_open
                    && !tabs.resources
                {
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
                if !tabs.dialog {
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
            Event::UserEvent(Action::DownloadChanged(id) | Action::Transfer(id, _)) => {
                let Some(tab) = tabs.readers.slots.iter().find(|t| t.id == id) else { return };
                let Some(project) = tab.project.as_ref() else {
                    return;
                };
                let current = tabs.readers.active();
                let hidden = (current.private || tab.private) && !(tabs.in_reader() && id == current.id);
                if let Event::UserEvent(Action::Transfer(_, cancel)) = event {
                    if !hidden && !tabs.dialog && (tabs.resources || current.id == id) {
                        if cancel {
                            project.cancel_download(id);
                        } else {
                            project.dismiss_download(id);
                        }
                    }
                } else {
                    project.acknowledge_download();
                    if !hidden {
                        let update = serde_json::json!({"id":id.to_string(),"download":project.download()});
                        let _ = toolbar.evaluate_script(&format!("window.downloadChanged?.({update})"));
                    }
                }
                return;
            }
            // A page that closes itself goes the same way as a tab that the person closes.
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::Engine(web_engine::Event::Close(view))) => {
                Action::Reader(readers::Command::Tab("close-tab", view.0))
            }
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::Engine(web_engine::Event::Question { view, id, site, ask })) => {
                use web_engine::{Permission, Question};
                let (kind, text, preset) = match ask {
                    Question::Alert(text) => ("alert", text, String::new()),
                    Question::Confirm(text) => ("confirm", text, String::new()),
                    Question::Prompt { message, default } => ("prompt", message, default),
                    Question::LeavePage => ("leave", String::new(), String::new()),
                    Question::Password { realm } => ("password", realm, String::new()),
                    Question::Permission(Permission::Location) => ("location", String::new(), String::new()),
                    Question::Permission(Permission::Notifications) => ("notifications", String::new(), String::new()),
                    // Camera and microphone stay off, and each engine has its own way to choose files.
                    Question::Permission(_) | Question::Files { .. } => {
                        if let Some(tab) = tabs.readers.slots.iter().find(|t| t.id == view.0) {
                            if let Some(project) = &tab.project { project.answer(id, web_engine::Answer::No); }
                        }
                        return;
                    }
                };
                let asked = serde_json::json!({"tab":view.0.to_string(),"id":id.to_string(),"site":site,"kind":kind,"text":text,"preset":preset});
                // The page stays in view, and the person can answer at once.
                let _ = toolbar.focus();
                let _ = toolbar.evaluate_script(&format!("window.askPage?.({asked})"));
                return;
            }
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::Answer(id, question, answer)) => {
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
                let title = Some(status.title.as_str()).filter(|title| !title.trim().is_empty());
                let visible = project.live() && (!t.private || (tabs.in_reader() && tabs.readers.active().id == id));
                if project.changed(&status) && !t.private && status.failure.is_none() {
                    if let Some(url) = &status.url {
                        library.visit(url);
                    }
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
                if tabs.selected != Some(Page::Web)
                    || tabs.readers.active().id != id
                    || tabs.dialog
                    || tabs.library_open
                    || tabs.resources
                {
                    if visible {
                        let origin = status.url.as_ref().map(|url| url.origin().ascii_serialization());
                        let update = serde_json::json!({"id":id.to_string(),"origin":origin,"title":title,"audible":status.playing});
                        let _ = toolbar.evaluate_script(&format!("window.updateTab?.({update})"));
                    }
                    return;
                }
                let update = serde_json::json!({"id":id.to_string(),"title":title,"audible":status.playing,"nav":nav.snapshot(&tabs),"saved": !tabs.private() && library.saved(status.url.as_ref()),"sitePrefs":site_prefs.snapshot_for(status.url.as_ref(), tabs.private())});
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
            Event::UserEvent(Action::Overlay(open)) => {
                host.overlay.set(open);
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
                let _ = host.layout(&toolbar, &tabs);
                // A Studio reply may have settled while the question was in front.
                Action::ResourceTick
            }
            Event::UserEvent(action) => action,
            _ => return,
        };
        let action = if let Action::DiscardDraft(_, revision) = action {
            let Some(confirmed) = pending.take() else { return };
            tabs.dialog = false;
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
            confirmed
        } else {
            if tabs.dialog
                && !matches!(
                    action,
                    Action::Writing(editor::Event::Enable(..) | editor::Event::Loaded(_) | editor::Event::Result(..))
                        | Action::Navigate(Request::Finished(..))
                        | Action::Memory(_)
                )
            {
                return;
            }
            if let Some(mode) = tabs.prompt(&action) {
                let session = match &action {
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
                            "window.checkDraft('{mode}', {}, '{prompt}', {}, {})",
                            serde_json::json!(session),
                            owner_close.is_some(),
                            matches!(action, Action::Exit) && tabs.readers.slots.iter().any(readers::Tab::unconfirmed_article)
                        ))
                        .is_err()
                {
                    if let Some(id) = owner_close.take() { close_reply(id, "stay"); }
                    tabs.dialog = false;
                    let _ = host.layout(&toolbar, &tabs);
                } else {
                    pending = Some(action);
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
        if let Action::Reader(readers::Command::Tab("close-tab", id)) = &action {
            let tab = tabs.readers.slots.iter().find(|t| t.id == *id);
            if tab.and_then(|t| t.project.as_ref()).is_some_and(project::Project::close) {
                return;
            }
        }
        #[cfg(feature = "project-preview")]
        if matches!(&action, Action::Navigate(Request::Link(..))) && editor.target.is_some() {
            return;
        }
        if matches!(&action,Action::Navigate(req) if nav.stale(req,&tabs)) {
            return;
        }
        let mut failed = false;
        let mut to_page = false;
        let mut library_notice = None;
        let resource_update = matches!(action, Action::ResourceTick | Action::Memory(_));
        let ready = matches!(action, Action::Ready);
        let reset_editor = !resource_update && !matches!(action,
            Action::Writing(_) | Action::SendDraft(..) | Action::ShowDraft(_) | Action::Focus | Action::Ready | Action::Appearance(_));
        let restore_focus = matches!(action, Action::Writing(editor::Event::Finish(_)));
        #[cfg(feature = "project-preview")]
        let restore_focus = restore_focus || matches!(action, Action::Writing(editor::Event::Applied(_, true)))
            || (matches!(action, Action::Navigate(Request::Cancel)) && nav.link_review());
        #[cfg(feature = "project-preview")]
        let focus_review = matches!(action, Action::Navigate(Request::Link(..)));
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
        let interrupts = match &action {
            Action::Reader(readers::Command::Tab(op, id)) => {
                matches!(*op, "select-tab" | "wake-tab" | "duplicate-tab")
                    || (matches!(*op, "close-tab" | "reset-tab") && tabs.in_reader() && tabs.readers.active().id == *id)
            }
            Action::Close(p) => tabs.selected == Some(*p),
            Action::Reader(readers::Command::Resources(_) | readers::Command::Label(..)) => false,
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
            Action::ResourceTick => {}
            Action::Memory(value) => tabs.accept_memory(value),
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
            #[cfg(any(target_os = "linux", all(windows, feature = "project-preview")))]
            Action::Shortcut(..) => return,
            #[cfg(target_os = "linux")]
            Action::Pane(_) => return,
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
                // A retry can arrive even after a wake review started fetching.
                // Keep the review rather than replacing an unconfirmed article.
                let waiting = tabs.readers.active().article_deadline().is_some();
                let notice = "Waiting for Markdown Studio. Try opening the page again shortly.";
                if waiting && matches!(req, Request::Confirm(_, false)) {
                    studio_notice = Some(notice);
                } else {
                    let req = match req {
                        Request::Finished(id, Ok(_)) if waiting => Request::Finished(id, Err(notice)),
                        other => other,
                    };
                    nav.handle(req, &mut tabs, &mut library, &host, &proxy, |html, id, tab| {
                        host.build(Document::Fixture(Page::Web), Some(proxy.clone()), Some((html, id, tab)))
                    });
                }
            }
            Action::Reader(readers::Command::Tab("reset-tab", id)) => tabs.reset_session(id),
            Action::Reader(readers::Command::RestoreSession) => {
                if !tabs.private() {
                    if let Some(url) = session_store
                        .take_previous()
                        .and_then(|saved| tabs.restore_session(saved))
                    {
                        nav.revisit(url, &mut tabs);
                    }
                }
            }
            Action::Reader(readers::Command::DismissSession) => {
                if !tabs.private() {
                    session_store.dismiss();
                }
            }
            Action::Reader(cmd) => {
                let forget = !tabs.private()
                    && matches!(&cmd, readers::Command::Saved(key) if matches!(key.as_str(), "history-off" | "clear-history"));
                #[cfg(target_os = "linux")]
                let previous = tabs.readers.active().id;
                library_notice = nav.controls(cmd, &mut tabs, &mut library).err();
                // Only the active page can forward keys. A pane click already
                // put focus in the right place, including inside an editor.
                #[cfg(target_os = "linux")]
                if !pane_click && tabs.readers.active().id != previous {
                    to_page = tabs.selected == Some(Page::Web) && tabs.readers.active().project.is_some();
                    if !to_page {
                        let _ = toolbar.focus();
                    }
                }
                if forget {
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
                if !tabs.private() {
                    let _ = site_prefs.clear_host(&host);
                }
            }
            Action::ClearSitePrefs => {
                if !tabs.private() {
                    let _ = site_prefs.clear_all();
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
                        .or_else(|| tabs.readers.active().url().cloned());
                    if let Some(host) = active_url.as_ref().and_then(site_prefs::normalized_host) {
                        let _ = site_prefs.toggle_darkened(&host);
                    }
                }
            }
            // A private page must not end up in the recovery files of the Studio.
            action @ (Action::SendDraft(..) | Action::SendArticle(..) | Action::ShowDraft(_) | Action::ShowArticle(..)) => {
                if !connected || tabs.private() { return; }
                let show = matches!(action, Action::ShowDraft(_) | Action::ShowArticle(..));
                let draft = match &action {
                    Action::SendDraft(revision, _) | Action::ShowDraft(revision) => Some(*revision),
                    _ => None,
                };
                // Only a confirmed transfer can be shown. The broker verifies its
                // original bytes and refuses a closed session rather than recreating it.
                let frame = match action {
                    Action::SendDraft(revision, text) if editor.enabled => pad.send(revision, &text),
                    Action::ShowDraft(revision) if editor.enabled => pad.show_sent(revision),
                    Action::ShowArticle(id, document) if matches!(tabs.readers.active().transfer.as_ref().map(|t| t.state), Some(readers::ArticleState::Opened | readers::ArticleState::Durable)) => tabs.send_article(id, document, nav.studio_review(id)),
                    Action::SendArticle(id, document) => tabs.send_article(id, document, nav.studio_review(id)),
                    _ => Err("The article changed. Choose Send to Studio again."),
                };
                let result = frame.and_then(|frame| {
                    use std::io::Write;
                    let mut out = std::io::stdout().lock();
                    if out.write_all(frame.as_bytes()).and_then(|()| out.flush()).is_err() {
                        if draft.is_none() {
                            if let Some(sent) = &mut tabs.readers.active_mut().transfer {
                                sent.state = readers::ArticleState::Retry;
                            }
                        }
                        return Err("Could not send to Markdown Studio.");
                    }
                    if show { let _ = writeln!(out, "return-to-app"); }
                    Ok(())
                });
                if let Some(revision) = draft {
                    if let Err(reason) = result {
                        let _ = toolbar.evaluate_script(&format!("window.draftReceipt?.({revision},false,{},false)", serde_json::json!(reason)));
                    }
                    return;
                }
                studio_notice = result.err();
            }
            Action::ChromeHeight(_) | Action::Overlay(_) | Action::ReturnToApp | Action::Edited(..) | Action::Ready | Action::Exit
            | Action::KeepDraft(_) | Action::DiscardDraft(..) | Action::AskingDraft(_)
            | Action::RecoveryOn | Action::RecoveryOff(_) | Action::Prepare(_) | Action::ReviewClose(_) | Action::Commit(_) | Action::CancelClose(_) | Action::Disconnected
            | Action::SaveDraft(..) | Action::MatchDraft(..) | Action::Receipt(..) | Action::Acknowledge(_) => {}
        }
        let remembers = !tabs.private();
        let opened = nav.open_next(&mut tabs, &host, &proxy, |url| remembers && site_prefs.is_always_external(url));
        let restore_focus = restore_focus || opened || to_page;
        // The saved choice for a site holds however its review began.
        if let Some(url) = nav.pending_url() {
            let external = !tabs.private() && site_prefs.is_always_external(url);
            nav.remember(external);
        }
        if let Some(project) = &tabs.readers.active().project {
            project.enable_writing(editor.enabled && !tabs.private() && editor.target.is_none() && !tabs.dialog);
        }
        tabs.update_resources(&proxy);
        *flow = tabs.wait_flow();
        if !resource_update && host.layout(&toolbar, &tabs).is_err() {
            *flow = ControlFlow::Exit;
            return;
        }
        // A link gesture originates in another engine view. Focus the
        // trusted controls before asking the user to review its address.
        #[cfg(feature = "project-preview")]
        if focus_review {
            let _ = toolbar.focus();
        }
        host.window.set_title(&tabs.title(nav.local_allowed(&tabs), nav.link_review()));
        let mut snapshot = tabs.snapshot();
        tabs.resource_snapshot(&mut snapshot);
        snapshot["examples"] = cfg!(feature = "browser-fixtures").into();
        let browser_theme = tabs.browser_theme(appearance.0);
        snapshot["theme"] = serde_json::json!(browser_theme);
        snapshot["motion"] = serde_json::json!(appearance.1);
        let active_web_url = if tabs.selected == Some(Page::Web) {
            tabs.readers
                .active()
                .project
                .as_ref()
                .and_then(|p| p.status().url)
                .or_else(|| tabs.readers.active().url().cloned())
        } else {
            nav.pending_url().cloned()
        };
        if tabs.selected == Some(Page::Web) {
            for tab in [Some(tabs.readers.active()), tabs.readers.split_tab()].into_iter().flatten() {
                let allowed = appearance.0 != ff_broker::Theme::Contrast && !tab.private;
                if let Some(project) = &tab.project {
                    project.darken(if allowed { site_prefs.darkened_hosts() } else { &[] });
                }
                if let Some(view) = &tab.view {
                    let darken = allowed && tab.url().is_some_and(|u| site_prefs.is_darkened(u));
                    let theme = if darken { ff_broker::Theme::Dark } else { browser_theme };
                    let (spacing, width) = tabs.reading_layout();
                    #[cfg(target_os = "linux")]
                    if tab.palette.get() != Some((theme, spacing, width)) && window::article_palette(view, theme, spacing, width) {
                        tab.palette.set(Some((theme, spacing, width)));
                    }
                    #[cfg(not(target_os = "linux"))]
                    let _ = view.evaluate_script(&format!(
                        "document.documentElement.dataset.theme={};document.body.style.lineHeight={spacing}/100;document.body.style.maxWidth='{width}ch'", serde_json::json!(theme)
                    ));
                }
            }
        }
        if !resource_update && !ready {
            session_store.save(&tabs);
        }
        snapshot["sitePrefs"] = site_prefs.snapshot_for(active_web_url.as_ref(), tabs.private());
        snapshot["session"] = session_store.snapshot(tabs.private());
        snapshot["split"] = tabs.readers.split_tab().map(|t| t.id.to_string()).into();
        snapshot["splitLeft"] = tabs.readers.panes().map(|(left, _)| left.id.to_string()).into();
        tabs.studio_snapshot(&mut snapshot, nav.studio_review(tabs.readers.active().id));
        if let Some(note) = studio_notice.take() {
            snapshot["studioNotice"] = note.into();
        }
        if let Some(note) = session_store.take_notice() {
            snapshot["sessionNotice"] = note.into();
        }
        if let Some(note) = library_notice {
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
        snapshot["library"] = if private {
            serde_json::json!({"bookmarks":[],"history":[],"available":false,"saved":false,"recording":false})
        } else {
            let native = tabs.readers.active().project.as_ref().and_then(|p| p.status().url);
            library.snapshot(if tabs.selected == Some(Page::Web) {
                native.as_ref().or_else(|| tabs.readers.active().url())
            } else {
                None
            })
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
