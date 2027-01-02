//! Files that a page gives. They go to the Downloads folder, never to a place that the page chooses. WebKit writes
//! to a private folder beside it, and a file gets its name when it is complete and was read again.
use super::{
    download_file::Staging,
    download_item::{folder, room, source, suggested, Phase, Status, INCOMPLETE, NOT_MADE, NO_FOLDER, WRITE_ERROR},
    Action,
};
use gtk::{
    cairo::{Format, ImageSurface},
    prelude::WidgetExt,
};
use image::{
    codecs::png::{CompressionType, FilterType, PngEncoder},
    ExtendedColorType, ImageEncoder,
};
use std::{
    cell::{Cell, RefCell},
    io::{BufWriter, Write},
    rc::{Rc, Weak},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;
use tauri::Url;
use web_engine::{Event, Export, ViewId};
use webkit2gtk::{
    glib::{self, clone::Downgrade, MainContext, WeakRef},
    Download, DownloadExt, PolicyDecisionExt, PrintError, PrintOperation, PrintOperationExt, ResponsePolicyDecision,
    ResponsePolicyDecisionExt, SnapshotOptions, SnapshotRegion, URIResponseExt, WebContext, WebContextExt, WebView,
    WebViewExt,
};

/// A picture of more would fill the memory of a small computer.
const MOST_PIXELS: usize = 40_000_000;
const LONGEST_SIDE: usize = 30_000;

struct Work {
    status: Status,
    transfer: Option<Download>,
    file: Option<Staging>,
    stop: Arc<AtomicBool>,
    last: Instant,
    /// What to say when it does not work out.
    broken: &'static str,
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

fn dimensions(width: i32, height: i32, scale: i32) -> Option<(usize, usize)> {
    let side = |length: i32| {
        usize::try_from(length.checked_mul(scale)?)
            .ok()
            .filter(|side| (1..=LONGEST_SIDE).contains(side))
    };
    let (width, height) = (side(width)?, side(height)?);
    (width * height <= MOST_PIXELS).then_some((width, height))
}

/// The colours of a picture that is small enough to keep, row by row.
fn pixels(picture: &ImageSurface) -> Option<(u32, u32, Vec<u8>)> {
    let (width, height) = dimensions(picture.width(), picture.height(), 1)?;
    if !matches!(picture.format(), Format::ARgb32 | Format::Rgb24) {
        return None;
    }
    let row = usize::try_from(picture.stride()).ok()?;
    let mut colours = Vec::with_capacity(width * height * 3);
    let read = picture.with_data(|data| {
        for line in data.chunks(row) {
            for pixel in line.as_chunks::<4>().0.iter().take(width) {
                let [_, red, green, blue] = u32::from_ne_bytes(*pixel).to_be_bytes();
                colours.extend([red, green, blue]);
            }
        }
    });
    read.ok()?;
    Some((width as u32, height as u32, colours))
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
        self.turn();
    }

    /// Another page is in the view. A file of the last one that is not drawn yet could show this one under the old name.
    pub fn turn(&self) {
        let late = |work: &&Work| work.transfer.is_none() && work.status.phase == Phase::Receiving;
        let late: Vec<u64> = self
            .work
            .borrow()
            .iter()
            .filter(late)
            .map(|work| work.status.id)
            .collect();
        for id in late {
            self.end(id, Phase::Failed, NOT_MADE);
        }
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
        let pdf = response
            .mime_type()
            .is_some_and(|mime| mime.eq_ignore_ascii_case("application/pdf"));
        let refused = (response.status_code() == 206).then_some(INCOMPLETE);
        let (id, uri) = self.list(suggested(raw), pdf, origin, total, INCOMPLETE, refused)?;
        self.with(id, |work| work.transfer = Some(download.clone()));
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

    /// Puts a file in the list and names a private place to write it, if there is one.
    fn list(
        &self,
        name: String,
        pdf: bool,
        origin: String,
        total: Option<u64>,
        broken: &'static str,
        refused: Option<&'static str>,
    ) -> Option<(u64, String)> {
        let staged = refused.map_or(Ok(()), Err).and_then(|()| {
            let folder = folder().ok_or(NO_FOLDER)?;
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
                pdf,
                origin,
                total,
                bytes: 0,
                message: problem.unwrap_or_default(),
                path: None,
            },
            transfer: None,
            file,
            stop: Arc::default(),
            last: Instant::now(),
            broken,
        });
        self.notify();
        Some((id, uri?))
    }

    /// Saves the page as a file. Only the person starts this, and no script of the page knows of it.
    pub fn export(self: &Rc<Self>, what: Export, title: &str, url: &Url) {
        let Some(view) = self.view.upgrade() else { return };
        let Some(origin) = source(url.as_str(), "") else { return };
        if !room(self.work.borrow().iter().map(|work| &work.status)) {
            return;
        }
        let name = suggested(&what.name(title, url));
        let Some((id, uri)) = self.list(name, what == Export::Pdf, origin, None, NOT_MADE, None) else {
            return;
        };
        if what == Export::Pdf {
            return self.paper(id, &view, &uri);
        }
        // A whole-document snapshot allocates the surface before WebKit tells us its dimensions.
        if what != Export::View
            || dimensions(view.allocated_width(), view.allocated_height(), view.scale_factor()).is_none()
        {
            return self.end(id, Phase::Failed, NOT_MADE);
        }
        let weak = Rc::downgrade(self);
        let cancel = None::<&gtk::gio::Cancellable>;
        view.snapshot(SnapshotRegion::Visible, SnapshotOptions::NONE, cancel, move |picture| {
            let Some(owner) = weak.upgrade().filter(|owner| owner.receives(id)) else {
                return;
            };
            // The window may have changed size or display since the request.
            let picture = picture.ok().and_then(|picture| ImageSurface::try_from(picture).ok());
            match picture.as_ref().and_then(pixels) {
                Some((width, height, colours)) => owner.publish(id, move |file| {
                    let mut out = BufWriter::new(file.create()?);
                    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
                        .write_image(&colours, width, height, ExtendedColorType::Rgb8)
                        .map_err(std::io::Error::other)?;
                    out.flush()?;
                    file.written()
                }),
                None => owner.end(id, Phase::Failed, NOT_MADE),
            }
        });
    }

    /// Prints into the file, on the paper that is usual where the person lives.
    fn paper(self: &Rc<Self>, id: u64, view: &WebView, uri: &str) {
        let settings = gtk::PrintSettings::new();
        // GTK finds this printer by its name in the language of the person.
        settings.set_printer(&glib::dgettext(Some("gtk30"), "Print to File"));
        settings.set(gtk::PRINT_SETTINGS_OUTPUT_URI, Some(uri));
        settings.set(gtk::PRINT_SETTINGS_OUTPUT_FILE_FORMAT, Some("pdf"));
        let print = PrintOperation::new(view);
        print.set_print_settings(&settings);
        print.set_page_setup(&gtk::PageSetup::new());
        let weak = Rc::downgrade(self);
        print.connect_failed(move |_, error| {
            if let Some(owner) = weak.upgrade().filter(|owner| owner.receives(id)) {
                // The other errors are about the page or the printer. This one comes from writing the file.
                let disk = error.matches(PrintError::General);
                owner.end(id, Phase::Failed, if disk { WRITE_ERROR } else { NOT_MADE });
            }
        });
        let weak = Rc::downgrade(self);
        // This comes after a failure too.
        print.connect_finished(move |_| {
            if let Some(owner) = weak.upgrade().filter(|owner| owner.receives(id)) {
                owner.publish(id, |file| file.written());
            }
        });
        print.print();
    }

    fn receives(&self, id: u64) -> bool {
        self.with(id, |work| work.status.phase == Phase::Receiving) == Some(true)
    }

    fn verify(self: &Rc<Self>, id: u64, item: &Download) {
        let received = item.received_data_length();
        self.with(id, |work| work.status.bytes = received);
        self.publish(id, move |_| Ok(received));
    }

    /// Reads the file again and gives it its name. `finish` writes what is still missing and says how much there has to
    /// be. It runs beside the window.
    fn publish(self: &Rc<Self>, id: u64, finish: impl FnOnce(&Staging) -> std::io::Result<u64> + Send + 'static) {
        let taken = self.with(id, |work| {
            work.transfer.take();
            work.status.phase = Phase::Verifying;
            let (expected, origin) = (work.status.total, work.status.origin.clone());
            Some((work.file.take()?, expected, origin, work.stop.clone(), work.broken))
        });
        let Some((stage, expected, origin, stop, broken)) = taken.flatten() else {
            return self.end(id, Phase::Failed, INCOMPLETE);
        };
        self.notify();
        let owner = Rc::downgrade(self);
        MainContext::ref_thread_default().spawn_local(async move {
            let flag = stop.clone();
            let result = tauri::async_runtime::spawn_blocking(move || {
                let size = finish(&stage).map_err(|_| WRITE_ERROR)?;
                stage.verify(size, expected, &origin, &flag).map_err(|_| broken)
            })
            .await;
            let Some(owner) = owner.upgrade().filter(|_| !stop.load(Ordering::Acquire)) else {
                return;
            };
            let saved = result
                .unwrap_or(Err(broken))
                .and_then(|file| file.publish().map_err(|_| WRITE_ERROR));
            match saved {
                Ok((path, identity)) => {
                    owner.with(id, |work| {
                        if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                            name.clone_into(&mut work.status.name);
                        }
                        work.status.bytes = identity.len;
                        work.status.path = Some((path, identity));
                    });
                    owner.end(id, Phase::Done, "");
                }
                Err(why) => owner.end(id, Phase::Failed, why),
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

    pub fn open(&self, id: u64) {
        self.with(id, |work| work.status.open());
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
    fn a_picture_of_a_page_keeps_its_colours_and_has_a_limit() {
        let blank = |width, height| ImageSurface::create(Format::ARgb32, width, height).unwrap();
        let picture = blank(3, 2);
        let paper = gtk::cairo::Context::new(&picture).unwrap();
        paper.set_source_rgb(1.0, 0.2, 0.0);
        paper.paint().unwrap();
        assert_eq!(pixels(&picture), Some((3, 2, [255, 51, 0].repeat(6))));
        assert_eq!(dimensions(4_000, 2_500, 2), Some((8_000, 5_000)));
        assert!(dimensions(4_000, 2_501, 2).is_none());
        assert!(pixels(&blank(30_000, 1)).is_some());
        assert!(pixels(&blank(30_001, 1)).is_none());
        assert!(pixels(&blank(8_000, 5_001)).is_none());
    }

    #[test]
    fn only_an_attachment_is_saved_instead_of_shown() {
        assert!(attachment(" ATTACHMENT ; filename=x"));
        assert!(!attachment("inline; filename=attachment"));
        assert!(!attachment("attachmentX"));
    }
}
