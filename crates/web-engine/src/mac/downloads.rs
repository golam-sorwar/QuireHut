//! Downloads. WebKit writes straight to the path that the application chose, and nothing here ever opens a file.
use super::{address, later, navigation::may_open, page::Page, questions::Pending, request};
use crate::{
    site_policy::{decide, Verdict, Visit},
    Answer, DownloadState, Event,
};
use block2::RcBlock;
use objc2::{
    msg_send,
    rc::{Retained, Weak},
    runtime::{AnyObject, ProtocolObject},
    sel, DefinedClass, MainThreadOnly,
};
use objc2_app_kit::{NSMenu, NSMenuItem, NSUserInterfaceItemIdentification};
use objc2_foundation::{
    ns_string, NSData, NSDictionary, NSError, NSKeyValueObservingOptions, NSObjectNSKeyValueObserverRegistration,
    NSProgress, NSProgressReporting, NSString, NSURLQuarantinePropertiesKey, NSURLRequest, NSURLResponse, NSURL,
};
use objc2_foundation::{NSObject, NSObjectProtocol};
use objc2_web_kit::{WKDownload, WKDownloadRedirectPolicy};
use std::{
    ffi::{c_char, c_int, c_void, CString},
    fs,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::{null_mut, NonNull},
};
use url::Url;

/// Of one page at the same time. A page can start any number of them.
const MOST_DOWNLOADS: usize = 32;
/// The file could not be made, for example because another one has its name. That one is not ours to remove.
const CANNOT_CREATE: isize = -3000;

pub(super) struct Download {
    id: u64,
    file: Retained<WKDownload>,
    progress: Retained<NSProgress>,
    /// It already went from http to https once.
    upgraded: bool,
    place: Option<Pending>,
    to: Option<PathBuf>,
    moved: bool,
}

impl Download {
    /// WebKit does not report a download that was stopped from here, so the part that is on the disk goes away here.
    fn stop(mut self) {
        // Without a place WebKit ends it itself.
        if self.place.take().is_some() {
            return;
        }
        let to = self.to.take();
        // At once, because the program may be about to end, and once more when WebKit has written its last.
        if let Some(path) = &to {
            let _ = fs::remove_file(path);
        }
        let stopped = RcBlock::new(move |_: *mut NSData| {
            if let Some(path) = &to {
                let _ = fs::remove_file(path);
            }
        });
        // SAFETY: Called on the main thread. The block is copied.
        unsafe { self.file.cancel(Some(&stopped)) };
    }
}

fn total(count: i64) -> Option<u64> {
    u64::try_from(count).ok().filter(|count| *count > 0)
}

impl Page {
    pub(super) fn download_items(&self, menu: &NSMenu, hit: &NSObject) {
        for item in menu.itemArray().to_vec() {
            let Some(name) = item.identifier() else { continue };
            if name.to_string() == "WKMenuItemIdentifierOpenLinkInNewWindow" {
                self.beside_item(menu, &item, hit);
                continue;
            }
            // SAFETY: Both checked selectors return an NSURL or nil on the hit-test result for this menu.
            let target: Option<Retained<NSURL>> = unsafe {
                match name.to_string().as_str() {
                    "WKMenuItemIdentifierDownloadLinkedFile" if hit.respondsToSelector(sel!(absoluteLinkURL)) => {
                        msg_send![hit, absoluteLinkURL]
                    }
                    "WKMenuItemIdentifierDownloadImage" if hit.respondsToSelector(sel!(absoluteImageURL)) => {
                        msg_send![hit, absoluteImageURL]
                    }
                    _ => continue,
                }
            };
            let Some(target) = target else { continue };
            // SAFETY: AppKit holds the URL with this one item and sends that item to the page's action.
            unsafe {
                item.setRepresentedObject(Some(&target));
                item.setTarget(Some(self));
                item.setAction(Some(sel!(saveBrowserFile:)));
            }
            // SiteView removes all unconverted WebKit downloads, including on systems without this delegate.
            item.setIdentifier(None);
        }
    }

    /// Puts "Open Link in Split View" below "Open Link in New Tab".
    fn beside_item(&self, menu: &NSMenu, above: &NSMenuItem, hit: &NSObject) {
        if !hit.respondsToSelector(sel!(absoluteLinkURL)) {
            return;
        }
        // SAFETY: The checked selector returns an NSURL or nil on the hit-test result for this menu.
        let link: Option<Retained<NSURL>> = unsafe { msg_send![hit, absoluteLinkURL] };
        let Some(link) = link.filter(|link| address(Some(link.clone())).is_some_and(|url| may_open(&url))) else {
            return;
        };
        let item = NSMenuItem::new(self.mtm());
        item.setTitle(ns_string!("Open Link in Split View"));
        // SAFETY: AppKit holds the URL with this one item and sends that item to the page's action.
        unsafe {
            item.setRepresentedObject(Some(&link));
            item.setTarget(Some(self));
            item.setAction(Some(sel!(openBeside:)));
        }
        menu.insertItem_atIndex(&item, menu.indexOfItem(above) + 1);
    }

    pub(super) fn beside(&self, item: &NSMenuItem) {
        let link = item.representedObject().and_then(|o| o.downcast::<NSURL>().ok());
        if let Some(url) = address(link) {
            self.open_beside(&url);
        }
    }

    pub(super) fn download_item(&self, item: &NSMenuItem) {
        let target = item.representedObject().and_then(|o| o.downcast::<NSURL>().ok());
        if let Some(url) = address(target) {
            if !self.may_download(&url, false, None) {
                return;
            }
            if let Some(request) = request(&url) {
                self.start_download(request, None);
                return;
            }
        }
        self.report(self.ivars().shared.number(), DownloadState::Failed);
    }

    pub(super) fn report(&self, id: u64, state: DownloadState) {
        self.send(Event::Download {
            view: self.id(),
            id,
            state,
        });
    }

    /// The rule list does not look at downloads, so each address and each redirect comes through here. One that fails
    /// before it has a name is reported too, or a click would seem to do nothing.
    pub(super) fn may_download(&self, url: &Url, upgraded: bool, id: Option<u64>) -> bool {
        // A main page is what makes http turn into https. A page may save what it made itself, which a main page may
        // not open.
        let visit = Visit {
            main: url.scheme() == "http",
            popup: false,
            click: true,
        };
        match decide(url, visit) {
            Verdict::Open => return true,
            Verdict::Secure(url) if !upgraded => {
                if let Some(request) = request(&url) {
                    self.start_download(request, id);
                    return false;
                }
            }
            _ => {}
        }
        self.report(
            id.unwrap_or_else(|| self.ivars().shared.number()),
            DownloadState::Failed,
        );
        false
    }

    pub(super) fn pending_downloads(&self) -> Vec<u64> {
        let this = self.ivars();
        let mut ids: Vec<_> = this.starting.borrow().iter().copied().collect();
        ids.extend(this.downloads.borrow().iter().filter(|d| d.to.is_none()).map(|d| d.id));
        ids.extend(
            this.exports
                .borrow()
                .iter()
                .filter(|(_, made)| made.wanted && made.to.is_none())
                .map(|(&id, _)| id),
        );
        ids
    }

    fn begin_download(&self) -> Option<u64> {
        let this = self.ivars();
        if self.closed() || this.starting.borrow().len() + this.downloads.borrow().len() >= MOST_DOWNLOADS {
            return None;
        }
        let id = this.shared.number();
        self.report(id, DownloadState::Preparing);
        Some(id)
    }

    fn start_download(&self, request: Retained<NSURLRequest>, previous: Option<u64>) {
        // An upgrade replaces the request, not the file in the list.
        let Some(id) = previous.or_else(|| self.begin_download()) else {
            return;
        };
        self.ivars().starting.borrow_mut().insert(id);
        let page = Weak::new(self);
        let started = RcBlock::new(move |download: NonNull<WKDownload>| {
            // SAFETY: WebKit passes a download that is alive during this call.
            let download = unsafe { download.as_ref() };
            match page.load() {
                Some(page) => page.take_download(download, Some(id)),
                // SAFETY: Called on the main thread.
                None => unsafe { download.cancel(None) },
            }
        });
        // After WebKit has its answer about the first address.
        let page = Weak::new(self);
        later(0.0, move || {
            let Some(page) = page.load() else { return };
            if page.ivars().starting.borrow().contains(&id) {
                // SAFETY: Called on the main thread. The block is copied.
                unsafe {
                    page.ivars()
                        .view
                        .startDownloadUsingRequest_completionHandler(&request, &started)
                };
            }
        });
    }

    pub(super) fn take_download(&self, file: &WKDownload, started: Option<u64>) {
        let id = match started {
            Some(id) => self.ivars().starting.borrow_mut().remove(&id).then_some(id),
            None => self.begin_download(),
        };
        let Some(id) = id else {
            // Cancelled while WebKit was starting, or no room.
            // SAFETY: Called on the main thread.
            return unsafe { file.cancel(None) };
        };
        let progress = file.progress();
        // SAFETY: The download keeps only a weak reference to its delegate. `remove` takes the observer away while
        // the progress is still alive.
        unsafe {
            file.setDelegate(Some(ProtocolObject::from_ref(self)));
            progress.addObserver_forKeyPath_options_context(
                self,
                ns_string!("completedUnitCount"),
                NSKeyValueObservingOptions::empty(),
                null_mut(),
            );
        }
        let file = Retained::from(file);
        self.ivars().downloads.borrow_mut().push(Download {
            id,
            file,
            progress,
            upgraded: started.is_some(),
            place: None,
            to: None,
            moved: false,
        });
    }

    fn remove(&self, found: impl Fn(&Download) -> bool) -> Option<Download> {
        let mut downloads = self.ivars().downloads.borrow_mut();
        let download = downloads.iter().position(found).map(|at| downloads.swap_remove(at))?;
        // SAFETY: Added in `take_download`, and each download is removed only once.
        unsafe {
            download
                .progress
                .removeObserver_forKeyPath(self, ns_string!("completedUnitCount"))
        };
        Some(download)
    }

    fn remove_file(&self, file: &WKDownload) -> Option<Download> {
        self.remove(|download| std::ptr::eq(&*download.file, file))
    }

    pub(super) fn judge_redirect(&self, file: &WKDownload, request: &NSURLRequest) -> WKDownloadRedirectPolicy {
        let known = self
            .ivars()
            .downloads
            .borrow()
            .iter()
            .find(|d| std::ptr::eq(&*d.file, file))
            .map(|d| (d.id, d.upgraded));
        if let (Some((id, upgraded)), Some(url)) = (known, address(request.URL())) {
            if self.may_download(&url, upgraded, Some(id)) {
                return WKDownloadRedirectPolicy::Allow;
            }
            // The refusal or replacement was reported by `may_download`.
            drop(self.remove_file(file));
        } else {
            self.lose(file);
        }
        WKDownloadRedirectPolicy::Cancel
    }

    pub(super) fn name_download(&self, file: &WKDownload, response: &NSURLResponse, name: &NSString, place: Pending) {
        let Some(url) = address(response.URL()) else {
            drop(place);
            return self.lose(file);
        };
        let id = {
            let mut downloads = self.ivars().downloads.borrow_mut();
            let Some(download) = downloads.iter_mut().find(|d| std::ptr::eq(&*d.file, file)) else {
                // The borrow ends before `place` says No to WebKit.
                drop(downloads);
                return drop(place);
            };
            download.place = Some(place);
            download.id
        };
        let total = total(response.expectedContentLength());
        self.report(
            id,
            DownloadState::Named {
                name: super::words(name),
                url,
                total,
            },
        );
    }

    fn lose(&self, file: &WKDownload) {
        if let Some(download) = self.remove_file(file) {
            self.report(download.id, DownloadState::Failed);
        }
    }

    pub(super) fn save_download(&self, id: u64, to: Option<PathBuf>) {
        if self.save_export(id, to.as_ref()) {
            return;
        }
        let place = {
            let mut downloads = self.ivars().downloads.borrow_mut();
            downloads.iter_mut().find(|d| d.id == id).and_then(|d| d.place.take())
        };
        let Some(place) = place else { return };
        // WebKit refuses a name that is taken. Looking first means that no path in `to` can be a file of the person.
        let free = to.as_ref().is_some_and(|path| fs::symlink_metadata(path).is_err());
        match to {
            Some(path) if free => {
                if let Some(download) = self.ivars().downloads.borrow_mut().iter_mut().find(|d| d.id == id) {
                    download.to = Some(path.clone());
                }
                place.answer(Answer::Files(vec![path]));
            }
            to => {
                let state = if to.is_some() {
                    DownloadState::Failed
                } else {
                    DownloadState::Cancelled
                };
                drop(self.remove(|d| d.id == id));
                drop(place);
                self.report(id, state);
            }
        }
    }

    pub(super) fn cancel_download(&self, id: u64) {
        if self.cancel_export(id) {
            return;
        }
        if self.ivars().starting.borrow_mut().remove(&id) {
            self.report(id, DownloadState::Cancelled);
        } else if let Some(download) = self.remove(|d| d.id == id) {
            download.stop();
            self.report(id, DownloadState::Cancelled);
        }
    }

    pub(super) fn end_downloads(&self) {
        self.ivars().starting.borrow_mut().clear();
        self.end_exports();
        while let Some(download) = self.remove(|_| true) {
            download.stop();
        }
    }

    pub(super) fn finish_download(&self, file: &WKDownload) {
        let Some(download) = self.remove_file(file) else { return };
        let safe = download.to.as_deref().is_some_and(quarantine);
        if let (false, Some(path)) = (safe, &download.to) {
            let _ = fs::remove_file(path);
        }
        self.report(
            download.id,
            if safe {
                DownloadState::Finished
            } else {
                DownloadState::Failed
            },
        );
    }

    pub(super) fn fail_download(&self, file: &WKDownload, error: &NSError) {
        let Some(download) = self.remove_file(file) else { return };
        if let (true, Some(path)) = (error.code() != CANNOT_CREATE, &download.to) {
            let _ = fs::remove_file(path);
        }
        self.report(download.id, DownloadState::Failed);
    }

    /// True when the report was about a download.
    pub(super) fn download_moved(&self, object: &AnyObject) -> bool {
        let mut downloads = self.ivars().downloads.borrow_mut();
        let found = downloads
            .iter_mut()
            .find(|d| std::ptr::addr_eq(Retained::as_ptr(&d.progress), object));
        found.map(|download| download.moved = true).is_some()
    }

    pub(super) fn moved_downloads(&self) -> Vec<(u64, DownloadState)> {
        let mut downloads = self.ivars().downloads.borrow_mut();
        let moved = downloads.iter_mut().filter_map(|download| {
            if !std::mem::take(&mut download.moved) || download.to.is_none() {
                return None;
            }
            let received = u64::try_from(download.progress.completedUnitCount()).unwrap_or(0);
            let total = total(download.progress.totalUnitCount());
            Some((download.id, DownloadState::Running { received, total }))
        });
        moved.collect()
    }
}

// In the library that every program on macOS is linked with.
unsafe extern "C" {
    fn getxattr(
        path: *const c_char,
        name: *const c_char,
        value: *mut c_void,
        size: usize,
        position: u32,
        options: c_int,
    ) -> isize;
}

fn marked(path: &Path) -> bool {
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: Both texts end with a zero. Without a place for the value this only asks how long it is.
    unsafe { getxattr(path.as_ptr(), c"com.apple.quarantine".as_ptr(), null_mut(), 0, 0, 0) >= 0 }
}

/// macOS asks before it opens a file from the internet, if the file says that it is one. WebKit normally writes this.
/// The address stays out of it, because macOS keeps a list of those, also for a private tab.
fn quarantine(path: &Path) -> bool {
    if marked(path) {
        return true;
    }
    let Some(file) = NSURL::from_file_path(path) else {
        return false;
    };
    write_mark(&file) && marked(path)
}

pub(super) fn write_mark(file: &NSURL) -> bool {
    let marks = NSDictionary::from_slices(
        &[ns_string!("LSQuarantineAgentName"), ns_string!("LSQuarantineType")],
        &[ns_string!("QuireHut"), ns_string!("LSQuarantineTypeWebDownload")],
    );
    // SAFETY: The key is a constant of the system, and its value is a dictionary of text, as it asks for.
    unsafe { file.setResourceValue_forKey_error(Some(&marks), NSURLQuarantinePropertiesKey) }.is_ok()
}
