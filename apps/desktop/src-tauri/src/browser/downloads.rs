//! Files that a page gives. They go to the Downloads folder, never to a place that the page chooses. WebKit writes
//! to a private folder beside it, and a file gets its name when it is complete and was read again.
use super::{
    download_file::Staging,
    download_item::{folder, room, source, suggested, Phase, Status, INCOMPLETE, NO_FOLDER, WRITE_ERROR},
    Action,
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;
use web_engine::{Event, ViewId};
use webkit2gtk::{
    glib::{clone::Downgrade, MainContext, WeakRef},
    Download, DownloadExt, PolicyDecisionExt, ResponsePolicyDecision, ResponsePolicyDecisionExt, URIResponseExt,
    WebContext, WebContextExt, WebView, WebViewExt,
};

struct Work {
    status: Status,
    transfer: Option<Download>,
    file: Option<Staging>,
    stop: Arc<AtomicBool>,
    last: Instant,
}

pub(super) struct Downloads {
    tab: u64,
    view: WeakRef<WebView>,
    events: EventLoopProxy<Action>,
    work: RefCell<Vec<Work>>,
    last: Cell<u64>,
    pending: Cell<bool>,
    /// The page that opened this one, until this one shows something itself.
    opener: RefCell<Weak<Downloads>>,
}

fn attachment(value: &str) -> bool {
    value
        .split(';')
        .next()
        .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("attachment"))
}

thread_local! {
    static OWNERS: RefCell<Vec<Weak<Downloads>>> = const { RefCell::new(Vec::new()) };
}

/// A download without a view that wants it ends here, before the engine could choose a place for it.
pub(super) fn watch(context: &WebContext) {
    context.connect_download_started(|_, download| {
        let page = download.web_view();
        let owner = OWNERS.with_borrow(|all| {
            all.iter()
                .filter_map(Weak::upgrade)
                .find(|owner| page.is_some() && owner.view.upgrade() == page)
        });
        if !owner.is_some_and(|owner| owner.start(download)) {
            download.cancel();
        }
    });
}

impl Downloads {
    pub fn install(view: &WebView, tab: u64, events: EventLoopProxy<Action>, opener: Option<&Rc<Self>>) -> Rc<Self> {
        let state = Rc::new(Self {
            tab,
            view: view.downgrade(),
            events,
            work: RefCell::default(),
            last: Cell::default(),
            pending: Cell::default(),
            opener: RefCell::new(opener.map(Rc::downgrade).unwrap_or_default()),
        });
        OWNERS.with_borrow_mut(|all| {
            all.retain(|owner| owner.strong_count() > 0);
            all.push(Rc::downgrade(&state));
        });
        state
    }

    /// The view shows a page of its own, so its files are its own too.
    pub fn settle(&self) {
        self.opener.take();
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
        // WebKitGTK can advertise a PDF viewer yet leave the whole tab blank.
        let pdf = response
            .mime_type()
            .is_some_and(|mime| mime.eq_ignore_ascii_case("application/pdf"));
        if !named && (!policy.is_main_frame_main_resource() || (!pdf && policy.is_mime_type_supported())) {
            return false;
        }
        if (200..300).contains(&response.status_code()) {
            policy.download();
        } else {
            policy.ignore();
        }
        true
    }

    fn start(self: &Rc<Self>, download: &Download) -> bool {
        // A window that was opened only for a file closes again, and the page that opened it has the file.
        let opener = self.opener.borrow().upgrade();
        if let Some(opener) = opener {
            let started = opener.start(download);
            let _ = self.events.send_event(Action::Engine(Event::Close(ViewId(self.tab))));
            return started;
        }
        if !room(self.work.borrow().iter().map(|work| &work.status)) {
            return false;
        }
        let weak = Rc::downgrade(self);
        download.connect_decide_destination(move |item, raw| {
            if weak.upgrade().and_then(|owner| owner.receive(item, raw)).is_none() {
                item.cancel();
            }
            // Never let WebKit fall through to its default destination.
            true
        });
        true
    }

    fn receive(self: &Rc<Self>, download: &Download, raw: &str) -> Option<()> {
        let response = download.response()?;
        let page = self.view.upgrade()?.uri().unwrap_or_default();
        let origin = source(&response.uri().unwrap_or_default(), &page)?;
        // The length of a compressed answer is not the length of the file.
        let total = response.http_headers().and_then(|headers| {
            let plain = headers
                .one("Content-Encoding")
                .is_none_or(|v| v.eq_ignore_ascii_case("identity"));
            headers.one("Content-Length").filter(|_| plain)?.parse().ok()
        });
        let name = suggested(raw);
        let staged = (response.status_code() != 206)
            .then(folder)
            .ok_or(INCOMPLETE)
            .and_then(|folder| {
                let folder = folder.ok_or(NO_FOLDER)?;
                let mut file = Staging::new(&folder.join(&name)).map_err(|_| WRITE_ERROR)?;
                let uri = file.uri().map_err(|_| WRITE_ERROR)?;
                Ok((file, uri))
            });
        let id = self.last.get() + 1;
        self.last.set(id);
        let problem = staged.as_ref().err().copied();
        let (file, uri) = staged.ok().unzip();
        self.work.borrow_mut().push(Work {
            status: Status {
                id,
                phase: problem.map_or(Phase::Receiving, |_| Phase::Failed),
                name,
                pdf: response
                    .mime_type()
                    .is_some_and(|mime| mime.eq_ignore_ascii_case("application/pdf")),
                origin,
                total,
                bytes: 0,
                message: problem.unwrap_or_default(),
                path: None,
            },
            transfer: uri.is_some().then(|| download.clone()),
            file,
            stop: Arc::default(),
            last: Instant::now(),
        });
        self.notify();
        let uri = uri?;
        let weak = Rc::downgrade(self);
        download.connect_received_data(move |item, _| {
            let Some(owner) = weak.upgrade() else { return };
            let told = owner.with(id, |work| {
                let due = work.transfer.is_some() && work.last.elapsed() >= Duration::from_millis(250);
                if due {
                    work.status.bytes = item.received_data_length();
                    work.last = Instant::now();
                }
                due
            });
            if told == Some(true) {
                owner.notify();
            }
        });
        let weak = Rc::downgrade(self);
        download.connect_failed(move |_, _| {
            if let Some(owner) = weak.upgrade().filter(|owner| owner.transfers(id)) {
                owner.end(id, Phase::Failed, INCOMPLETE);
            }
        });
        let weak = Rc::downgrade(self);
        download.connect_finished(move |item| {
            if let Some(owner) = weak.upgrade().filter(|owner| owner.transfers(id)) {
                owner.verify(id, item);
            }
        });
        download.set_allow_overwrite(false);
        download.set_destination(&uri);
        Some(())
    }

    fn verify(self: &Rc<Self>, id: u64, item: &Download) {
        let received = item.received_data_length();
        let taken = self.with(id, |work| {
            work.transfer.take();
            work.status.phase = Phase::Verifying;
            work.status.bytes = received;
            let (expected, origin) = (work.status.total, work.status.origin.clone());
            Some((work.file.take()?, expected, origin, work.stop.clone()))
        });
        let Some((stage, expected, origin, stop)) = taken.flatten() else {
            return self.end(id, Phase::Failed, INCOMPLETE);
        };
        self.notify();
        let owner = Rc::downgrade(self);
        MainContext::ref_thread_default().spawn_local(async move {
            let flag = stop.clone();
            let result =
                tauri::async_runtime::spawn_blocking(move || stage.verify(received, expected, &origin, &flag)).await;
            let Some(owner) = owner.upgrade().filter(|_| !stop.load(Ordering::Acquire)) else {
                return;
            };
            match result.map(|checked| checked.map(|file| file.publish())) {
                Ok(Ok(Ok(path))) => {
                    owner.with(id, |work| {
                        if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                            name.clone_into(&mut work.status.name);
                        }
                        work.status.path = Some(path);
                    });
                    owner.end(id, Phase::Done, "");
                }
                Ok(Ok(Err(_))) => owner.end(id, Phase::Failed, WRITE_ERROR),
                _ => owner.end(id, Phase::Failed, INCOMPLETE),
            }
        });
    }

    fn with<T>(&self, id: u64, change: impl FnOnce(&mut Work) -> T) -> Option<T> {
        self.work
            .borrow_mut()
            .iter_mut()
            .find(|work| work.status.id == id)
            .map(change)
    }

    fn transfers(&self, id: u64) -> bool {
        self.with(id, |work| work.transfer.is_some()) == Some(true)
    }

    fn end(&self, id: u64, phase: Phase, message: &'static str) {
        let taken = self.with(id, |work| {
            work.stop.store(true, Ordering::Release);
            work.status.phase = phase;
            work.status.message = message;
            (work.transfer.take(), work.file.take())
        });
        let Some((transfer, file)) = taken else { return };
        if let Some(item) = transfer {
            item.cancel();
        }
        // Native cancellation can dispatch callbacks. Clean only this transfer.
        drop(file);
        self.notify();
    }

    pub fn busy(&self) -> bool {
        self.work.borrow().iter().any(|work| work.status.phase.busy())
    }

    pub fn cancel(&self, id: u64) {
        if self.with(id, |work| work.status.phase.busy()) == Some(true) {
            self.end(id, Phase::Cancelled, "");
        }
    }

    pub fn cancel_all(&self) {
        let all: Vec<u64> = self.work.borrow().iter().map(|work| work.status.id).collect();
        for id in all {
            self.cancel(id);
        }
    }

    pub fn dismiss(&self, id: u64) {
        self.work
            .borrow_mut()
            .retain(|work| work.status.id != id || work.status.phase.busy());
        self.notify();
    }

    pub fn reveal(&self, id: u64) {
        self.with(id, |work| work.status.reveal());
        self.notify();
    }

    fn notify(&self) {
        if !self.pending.replace(true) {
            let _ = self.events.send_event(Action::DownloadChanged(self.tab));
        }
    }

    pub fn snapshot(&self) -> serde_json::Value {
        let work = self.work.borrow();
        serde_json::json!(work.iter().map(|work| &work.status).collect::<Vec<_>>())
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
