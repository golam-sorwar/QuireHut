//! One user-approved, main-frame HTTPS attachment per live tab. The page
//! never chooses a path. WebKit writes to private staging after Save.
use super::{
    backend::public_navigation,
    download_file::{can_record_source, suggested, Numbering, Staging},
    reader, Action,
};
use gtk::prelude::*;
use std::{
    cell::{Cell, RefCell},
    io::{self, ErrorKind},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;
use tauri::Url;
use webkit2gtk::{
    Download, DownloadExt, NavigationAction, NavigationType, PolicyDecisionExt, ResponsePolicyDecision,
    ResponsePolicyDecisionExt, URIRequestExt, URIResponseExt, WebContext, WebContextExt, WebView,
};

const WRITE_ERROR: &str = "Could not save this file. Choose a new name in a writable local folder.";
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

struct Grant {
    url: Url,
    clicked: Instant,
}
impl Grant {
    fn direct_link(
        uri: &str,
        method: Option<&str>,
        kind: NavigationType,
        gesture: bool,
        redirect: bool,
    ) -> Option<Self> {
        if kind != NavigationType::LinkClicked || !gesture || redirect || method != Some("GET") {
            return None;
        }
        Some(Self {
            url: download_url(uri)?,
            clicked: Instant::now(),
        })
    }

    fn matches(&self, url: &Url) -> bool {
        self.clicked.elapsed() < Duration::from_secs(30) && &self.url == url && reader::allowed(url)
    }
}

pub(super) struct Downloads {
    tab: u64,
    events: EventLoopProxy<Action>,
    click: RefCell<Option<Grant>>,
    allowed: RefCell<Option<Grant>>,
    work: RefCell<Option<Work>>,
    pending: Cell<bool>,
}

fn public_get(request: &webkit2gtk::URIRequest) -> Option<Url> {
    if request.http_method().as_deref() != Some("GET") {
        return None;
    }
    download_url(&request.uri()?)
}

fn download_url(uri: &str) -> Option<Url> {
    if uri.len() > 4096 {
        return None;
    }
    let mut url = Url::parse(uri).ok()?;
    if !can_record_source(&url) {
        return None;
    }
    // Check callbacks before removing the fragment, then check the exact
    // network destination. An attachment click cannot approve a search.
    url.set_fragment(None);
    public_navigation(&url).then_some(url)
}

fn attachment(value: &str) -> bool {
    value
        .split(';')
        .next()
        .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("attachment"))
}

impl Downloads {
    pub fn install(context: &WebContext, view: &WebView, tab: u64, events: EventLoopProxy<Action>) -> Rc<Self> {
        let state = Rc::new(Self {
            tab,
            events,
            click: RefCell::default(),
            allowed: RefCell::default(),
            work: RefCell::default(),
            pending: Cell::default(),
        });
        let weak = Rc::downgrade(&state);
        let source = view.downgrade();
        context.connect_download_started(move |_, download| {
            if let (Some(owner), Some(page)) = (weak.upgrade(), source.upgrade()) {
                if owner.start(&page, download) {
                    return;
                }
            }
            download.cancel();
        });
        state
    }

    pub fn navigation(&self, page: &WebView, action: &mut NavigationAction, uri: &str, method: Option<&str>) -> bool {
        self.click.take();
        self.allowed.take();
        if !page.is_drawable() || self.busy() {
            return false;
        }
        let Some(grant) = Grant::direct_link(
            uri,
            method,
            action.navigation_type(),
            action.is_user_gesture(),
            action.is_redirect(),
        ) else {
            return false;
        };
        self.click.replace(Some(grant));
        true
    }

    /// Consume a response only for an explicit attachment. Ordinary content
    /// still goes through the native view's navigation and MIME checks.
    pub fn response(&self, page: &WebView, policy: &ResponsePolicyDecision) -> bool {
        // The first top-level response spends the click even if it renders
        // inline. A frame cannot claim or consume the top-level response.
        let link = if policy.is_main_frame_main_resource() {
            self.click.take()
        } else {
            None
        };
        let Some(response) = policy.response() else {
            return false;
        };
        let Some(headers) = response.http_headers() else {
            return false;
        };
        if !headers.one("Content-Disposition").is_some_and(|v| attachment(&v)) {
            return false;
        }
        let url = policy.request().as_ref().and_then(public_get);
        let accepted = page.is_drawable()
            && !self.busy()
            && response.status_code() == 200
            && headers.one("Content-Range").is_none()
            && headers
                .one("Content-Encoding")
                .is_none_or(|v| v.eq_ignore_ascii_case("identity"))
            && link.as_ref().zip(url.as_ref()).is_some_and(|(grant, url)| {
                grant.matches(url) && response.uri().and_then(|s| download_url(&s)).as_ref() == Some(url)
            });
        if accepted {
            self.allowed.replace(link);
            policy.download();
        } else {
            policy.ignore();
        }
        true
    }

    fn start(self: &Rc<Self>, page: &WebView, download: &Download) -> bool {
        let Some(grant) = self.allowed.take() else { return false };
        let Some(url) = download.request().as_ref().and_then(public_get) else {
            return false;
        };
        if !grant.matches(&url) || !page.is_drawable() || self.busy() || download.web_view().as_ref() != Some(page) {
            return false;
        }
        let weak = Rc::downgrade(self);
        let source = page.downgrade();
        download.connect_decide_destination(move |item, raw| {
            let selected = weak
                .upgrade()
                .zip(source.upgrade())
                .is_some_and(|(owner, page)| owner.choose(&page, item, raw, &url));
            if !selected {
                item.cancel();
            }
            // Never let WebKit fall through to its default destination.
            true
        });
        true
    }

    fn choose(self: &Rc<Self>, page: &WebView, download: &Download, raw: &str, url: &Url) -> bool {
        if !page.is_drawable() || self.busy() {
            return false;
        }
        let Some(parent) = page.toplevel().and_then(|w| w.downcast::<gtk::Window>().ok()) else {
            return false;
        };
        let Some(response) = download.response() else {
            return false;
        };
        if response.uri().and_then(|s| download_url(&s)).as_ref() != Some(url) {
            return false;
        }
        let total = match response.http_headers().and_then(|h| h.one("Content-Length")) {
            Some(value) => match value.parse::<u64>() {
                Ok(n) => Some(n),
                Err(_) => return false,
            },
            None => None,
        };
        let name = suggested(raw);
        let origin = url.origin().ascii_serialization();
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
        self.click.take();
        self.allowed.take();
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
    fn a_download_needs_a_recordable_origin_before_the_fragment_is_removed() {
        for input in [
            "https://123456.example.org/report.pdf",
            "https://example.org/report#id_token=sample",
            "https://example.org/report#%73tate=sample",
            "https://example.org/report?ticket=sample#page=4",
            "https://www.google.com/search?q=backup+codes#page=4",
            "https://example.org/report?%73tate=sample",
            "https://example.org/%63allback/report",
        ] {
            assert!(download_url(input).is_none(), "{input}");
        }
        let ordinary = "https://files.example.org/files/report.pdf?part=2";
        assert_eq!(download_url(&format!("{ordinary}#page=4")).unwrap().as_str(), ordinary);
    }

    #[test]
    fn only_a_direct_link_can_request_an_attachment_with_a_fragment() {
        let uri = "https://files.example.org/report.pdf?part=2#page=4";
        let link = NavigationType::LinkClicked;
        assert!(!public_navigation(&Url::parse(uri).unwrap()));
        let grant = Grant::direct_link(uri, Some("GET"), link, true, false).unwrap();
        assert!(grant.matches(&Url::parse("https://files.example.org/report.pdf?part=2").unwrap()));
        assert!(Grant::direct_link(uri, Some("GET"), link, true, true).is_none());
        assert!(Grant::direct_link(uri, Some("GET"), link, false, false).is_none());
        assert!(Grant::direct_link(uri, Some("POST"), link, true, false).is_none());
        assert!(Grant::direct_link(uri, Some("GET"), NavigationType::Reload, true, false).is_none());
    }

    #[test]
    fn a_grant_binds_the_exact_live_https_request() {
        let url = Url::parse("https://example.org/doc?id=1").unwrap();
        let mut grant = Grant {
            url: url.clone(),
            clicked: Instant::now(),
        };
        assert!(grant.matches(&url));
        for other in [
            "https://example.org/doc?id=2",
            "https://other.example.org/doc?id=1",
            "http://localhost:8000/",
        ] {
            assert!(!grant.matches(&Url::parse(other).unwrap()));
        }
        grant.clicked -= Duration::from_secs(31);
        assert!(!grant.matches(&url));
        assert!(attachment(" ATTACHMENT ; filename=x"));
        assert!(!attachment("inline; filename=attachment"));
        assert!(!attachment("attachmentX"));
    }
}
