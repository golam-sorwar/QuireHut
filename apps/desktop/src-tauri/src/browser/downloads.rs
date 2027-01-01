//! One download at a time for each tab. The person always chooses the place, never the page. WebKit writes to a
//! private folder beside it, and the file gets its name when it is complete.
use super::{
    backend::public_destination,
    download_file::{suggested, Numbering, Staging},
    Action,
};
use gtk::prelude::*;
use std::{
    cell::{Cell, RefCell},
    io::{self, ErrorKind},
    rc::{Rc, Weak},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;
use tauri::Url;
use webkit2gtk::{
    Download, DownloadExt, PolicyDecisionExt, ResponsePolicyDecision, ResponsePolicyDecisionExt, URIResponseExt,
    WebContext, WebContextExt, WebView, WebViewExt,
};

const WRITE_ERROR: &str = "Could not save this file. Choose a new name in a writable local folder.";
const ONE: &str = "This tab saves one file at a time. Start the next one when this one is done.";
const INCOMPLETE: &str = "The download was interrupted or could not be verified. No copy was saved.";

#[derive(Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Choosing,
    Receiving,
    Verifying,
    Done,
    Failed,
    Cancelled,
}

#[derive(serde::Serialize)]
struct Status {
    phase: Phase,
    origin: String,
    name: String,
    bytes: u64,
    total: Option<u64>,
    message: &'static str,
}

struct Work {
    status: Status,
    transfer: Option<Download>,
    dialog: Option<gtk::FileChooserNative>,
    file: Option<Staging>,
    stop: Arc<AtomicBool>,
    last: Instant,
}

pub(super) struct Downloads {
    tab: u64,
    events: EventLoopProxy<Action>,
    work: RefCell<Option<Work>>,
    pending: Cell<bool>,
}

/// The site that a file comes from. A page can also make a file itself, which then belongs to the site of the page.
fn source(uri: &str, page: &str) -> Option<String> {
    let url = Url::parse(uri).ok()?;
    let site = if matches!(url.scheme(), "blob" | "data") {
        Url::parse(page).ok()?
    } else {
        url
    };
    public_destination(&site).then(|| site.origin().ascii_serialization())
}

fn attachment(value: &str) -> bool {
    value
        .split(';')
        .next()
        .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("attachment"))
}

thread_local! {
    static OWNERS: RefCell<Vec<(gtk::glib::WeakRef<WebView>, Weak<Downloads>)>> = const { RefCell::new(Vec::new()) };
}

/// A download without a view that wants it ends here, before the engine could choose a place for it.
pub(super) fn watch(context: &WebContext) {
    context.connect_download_started(|_, download| {
        let owner = download.web_view().and_then(|page| {
            OWNERS.with_borrow(|all| {
                let (_, owner) = all.iter().find(|(view, _)| view.upgrade().as_ref() == Some(&page))?;
                Some((page, owner.upgrade()?))
            })
        });
        if !owner.is_some_and(|(page, owner)| owner.start(&page, download)) {
            download.cancel();
        }
    });
}

impl Downloads {
    pub fn install(view: &WebView, tab: u64, events: EventLoopProxy<Action>) -> Rc<Self> {
        let state = Rc::new(Self {
            tab,
            events,
            work: RefCell::default(),
            pending: Cell::default(),
        });
        OWNERS.with_borrow_mut(|all| {
            all.retain(|(view, _)| view.upgrade().is_some());
            all.push((view.downgrade(), Rc::downgrade(&state)));
        });
        state
    }

    /// Turns an answer that is meant to be kept, or that the engine cannot show, into a download.
    pub fn response(&self, policy: &ResponsePolicyDecision) -> bool {
        let Some(response) = policy.response() else {
            return false;
        };
        let named = response
            .http_headers()
            .and_then(|headers| headers.one("Content-Disposition"))
            .is_some_and(|value| attachment(&value));
        if !named && (policy.is_mime_type_supported() || !policy.is_main_frame_main_resource()) {
            return false;
        }
        if (200..300).contains(&response.status_code()) {
            policy.download();
        } else {
            policy.ignore();
        }
        true
    }

    fn start(self: &Rc<Self>, page: &WebView, download: &Download) -> bool {
        if !page.is_drawable() {
            return false;
        }
        if self.busy() {
            if let Some(work) = self.work.borrow_mut().as_mut() {
                work.status.message = ONE;
            }
            self.notify();
            return false;
        }
        let weak = Rc::downgrade(self);
        let view = page.downgrade();
        // Nothing is written before the person has chosen a place, whatever started the download.
        download.connect_decide_destination(move |item, raw| {
            let selected = weak
                .upgrade()
                .zip(view.upgrade())
                .is_some_and(|(owner, page)| owner.choose(&page, item, raw));
            if !selected {
                item.cancel();
            }
            // Never let WebKit fall through to its default destination.
            true
        });
        true
    }

    fn choose(self: &Rc<Self>, page: &WebView, download: &Download, raw: &str) -> bool {
        if !page.is_drawable() || self.busy() {
            return false;
        }
        let Some(parent) = page.toplevel().and_then(|w| w.downcast::<gtk::Window>().ok()) else {
            return false;
        };
        let Some(response) = download.response() else {
            return false;
        };
        let (uri, shown) = (response.uri().unwrap_or_default(), page.uri().unwrap_or_default());
        let Some(origin) = source(&uri, &shown) else {
            return false;
        };
        // The length of a compressed answer is not the length of the file.
        let total = response.http_headers().and_then(|headers| {
            let plain = headers
                .one("Content-Encoding")
                .is_none_or(|v| v.eq_ignore_ascii_case("identity"));
            headers.one("Content-Length").filter(|_| plain)?.parse().ok()
        });
        let name = suggested(raw);
        let title = format!("Save a copy from {origin}");
        let chooser = gtk::FileChooserNative::new(
            Some(&title),
            Some(&parent),
            gtk::FileChooserAction::Save,
            Some("Save copy"),
            Some("Cancel"),
        );
        chooser.set_local_only(true);
        chooser.set_modal(true);
        chooser.set_current_name(&name);
        let stop = Arc::new(AtomicBool::new(false));
        self.work.replace(Some(Work {
            status: Status {
                phase: Phase::Choosing,
                name,
                origin,
                total,
                bytes: 0,
                message: "",
            },
            transfer: Some(download.clone()),
            dialog: Some(chooser.clone()),
            file: None,
            stop: stop.clone(),
            last: Instant::now(),
        }));
        let weak = Rc::downgrade(self);
        let source = page.downgrade();
        let numbering = RefCell::new(Numbering::default());
        chooser.connect_response(move |dialog, answer| {
            let Some(owner) = weak.upgrade() else { return };
            if !owner
                .work
                .borrow()
                .as_ref()
                .is_some_and(|w| Arc::ptr_eq(&w.stop, &stop) && w.dialog.as_ref() == Some(dialog))
            {
                return;
            }
            if answer != gtk::ResponseType::Accept || !source.upgrade().is_some_and(|page| page.is_drawable()) {
                owner.cancel();
                return;
            }
            if let Err(e) = owner.destination(dialog, &numbering) {
                owner.end(
                    Phase::Failed,
                    if e.kind() == ErrorKind::AlreadyExists {
                        "A file already has this name. Choose a different name."
                    } else {
                        WRITE_ERROR
                    },
                );
            }
        });
        let weak = Rc::downgrade(self);
        download.connect_received_data(move |item, _| {
            if let Some(owner) = weak.upgrade().filter(|owner| owner.owns(item)) {
                let mut state = owner.work.borrow_mut();
                if let Some(work) = state.as_mut() {
                    if work.last.elapsed() >= Duration::from_millis(250) {
                        work.status.bytes = item.received_data_length();
                        work.last = Instant::now();
                        owner.notify();
                    }
                }
            }
        });
        let weak = Rc::downgrade(self);
        download.connect_failed(move |item, _| {
            if let Some(owner) = weak.upgrade().filter(|owner| owner.owns(item)) {
                owner.end(Phase::Failed, INCOMPLETE)
            }
        });
        let weak = Rc::downgrade(self);
        download.connect_finished(move |item| {
            if let Some(owner) = weak.upgrade().filter(|owner| owner.owns(item)) {
                owner.verify(item)
            }
        });
        self.notify();
        chooser.show();
        true
    }

    fn destination(&self, dialog: &gtk::FileChooserNative, numbering: &RefCell<Numbering>) -> io::Result<()> {
        let path = dialog.filename().ok_or(ErrorKind::InvalidInput)?;
        let mut file = match Staging::new(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                // Keep the same pending transfer. Do not give WebKit a URI
                // until the person accepts a free name in the native chooser.
                let name = numbering.borrow_mut().suggest(&path)?;
                if !dialog.set_current_folder(path.parent().ok_or(ErrorKind::InvalidInput)?) {
                    return Err(e);
                }
                let title = {
                    let mut state = self.work.borrow_mut();
                    let Some(work) = state.as_mut() else { return Ok(()) };
                    work.status.name.clone_from(&name);
                    format!("Name in use. Save a copy from {}", work.status.origin)
                };
                dialog.set_title(&title);
                dialog.set_current_name(&name);
                self.notify();
                dialog.show();
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        let uri = file.uri()?;
        let transfer = {
            let mut state = self.work.borrow_mut();
            let Some(work) = state.as_mut() else { return Ok(()) };
            work.dialog.take();
            work.status.name = path
                .file_name()
                .and_then(|s| s.to_str())
                .map(suggested)
                .unwrap_or_default();
            work.status.phase = Phase::Receiving;
            work.file = Some(file);
            work.transfer.clone()
        };
        if let Some(item) = transfer {
            self.notify();
            item.set_allow_overwrite(false);
            item.set_destination(&uri);
        }
        Ok(())
    }

    fn verify(self: &Rc<Self>, item: &Download) {
        let received = item.received_data_length();
        let (stage, expected, origin, stop) = {
            let mut state = self.work.borrow_mut();
            let Some(work) = state.as_mut() else { return };
            work.transfer.take();
            work.status.phase = Phase::Verifying;
            work.status.bytes = received;
            (
                work.file.take(),
                work.status.total,
                work.status.origin.clone(),
                work.stop.clone(),
            )
        };
        let Some(stage) = stage else {
            self.end(Phase::Failed, INCOMPLETE);
            return;
        };
        self.notify();
        let owner = Rc::downgrade(self);
        gtk::glib::MainContext::ref_thread_default().spawn_local(async move {
            let flag = stop.clone();
            let result =
                tauri::async_runtime::spawn_blocking(move || stage.verify(received, expected, &origin, &flag)).await;
            let Some(owner) = owner.upgrade().filter(|_| !stop.load(Ordering::Acquire)) else {
                return;
            };
            match result {
                Ok(Ok(file)) => match file.publish() {
                    Ok(()) => owner.end(Phase::Done, ""),
                    Err(_) => owner.end(Phase::Failed, WRITE_ERROR),
                },
                _ => owner.end(Phase::Failed, INCOMPLETE),
            }
        });
    }

    fn owns(&self, item: &Download) -> bool {
        self.work.borrow().as_ref().and_then(|w| w.transfer.as_ref()) == Some(item)
    }
    fn end(&self, phase: Phase, message: &'static str) {
        let (dialog, transfer, file) = {
            let mut state = self.work.borrow_mut();
            let Some(work) = state.as_mut() else { return };
            work.stop.store(true, Ordering::Release);
            work.status.phase = phase;
            work.status.message = message;
            (work.dialog.take(), work.transfer.take(), work.file.take())
        };
        if let Some(dialog) = dialog {
            dialog.hide();
        }
        if let Some(item) = transfer {
            item.cancel();
        }
        // Native cancellation can dispatch callbacks. Clean only this transfer.
        drop(file);
        self.notify();
    }
    pub fn busy(&self) -> bool {
        self.work
            .borrow()
            .as_ref()
            .is_some_and(|w| !w.stop.load(Ordering::Acquire))
    }
    pub fn cancel(&self) {
        if self.busy() {
            self.end(Phase::Cancelled, "");
        }
    }
    pub fn dismiss(&self) {
        if !self.busy() {
            self.work.take();
            self.notify();
        }
    }
    pub fn hide(&self) {
        if self.work.borrow().as_ref().is_some_and(|w| w.dialog.is_some()) {
            self.cancel();
        }
    }
    fn notify(&self) {
        if !self.pending.replace(true) {
            let _ = self.events.send_event(Action::DownloadChanged(self.tab));
        }
    }
    pub fn snapshot(&self) -> serde_json::Value {
        serde_json::json!(self.work.borrow().as_ref().map(|w| &w.status))
    }
    pub fn acknowledge(&self) {
        self.pending.set(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_comes_from_a_public_site_or_from_the_page_itself() {
        let page = "https://example.org/editor?state=sample";
        for (uri, site) in [
            (
                "https://files.example.org/report?ticket=sample#page=4",
                "https://files.example.org",
            ),
            ("https://accounts.example.org/export", "https://accounts.example.org"),
            ("blob:https://example.org/0b1c", "https://example.org"),
            ("data:text/plain,notes", "https://example.org"),
        ] {
            assert_eq!(source(uri, page).as_deref(), Some(site), "{uri}");
        }
        for uri in [
            "https://127.0.0.1/x",
            "https://printer/x",
            "http://example.org/x",
            "file:///etc/passwd",
        ] {
            assert!(source(uri, page).is_none(), "{uri}");
        }
        assert!(source("blob:null/0b1c", "file:///tmp/page").is_none());
    }

    #[test]
    fn only_an_attachment_is_saved_instead_of_shown() {
        assert!(attachment(" ATTACHMENT ; filename=x"));
        assert!(!attachment("inline; filename=attachment"));
        assert!(!attachment("attachmentX"));
    }
}
