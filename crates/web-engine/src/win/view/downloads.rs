//! Downloads: named by the website, placed by the Browser, then reported until they end. The engine saves the
//! file itself and keeps its mark of the web.
use super::{Download, View, CHANGED_GAP};
use crate::{
    win::{
        ask::{Deferred, Pending},
        util::text,
    },
    DownloadState, Event, Url,
};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};
use webview2_com::{BytesReceivedChangedEventHandler, Microsoft::Web::WebView2::Win32::*, StateChangedEventHandler};
use windows::core::Result;

/// Download numbers count over all views, so that a download keeps its number when the Browser moves it to another
/// tab.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

impl View {
    pub(super) fn on_download(self: &Rc<Self>, args: Option<ICoreWebView2DownloadStartingEventArgs>) -> Result<()> {
        let Some(args) = args else { return Ok(()) };
        if self.closed.get() {
            // SAFETY: a COM call on the UI thread on arguments of this event.
            return unsafe { args.SetCancel(true) };
        }
        // SAFETY: COM calls on the UI thread on arguments of this event; out values are locals.
        unsafe {
            let operation = args.DownloadOperation()?;
            let Ok(url) = Url::parse(&text(|value| operation.Uri(value))) else {
                return args.SetCancel(true);
            };
            // The engine proposes a path from the website's name; only the name is passed on.
            let proposed = text(|value| args.ResultFilePath(value));
            let name = Path::new(&proposed)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let total = total(&operation);
            let deferral = args.GetDeferral()?;
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            self.downloads.borrow_mut().insert(
                id,
                Download {
                    ask: Some(Deferred::new(deferral, Pending::Download(args))),
                    operation,
                },
            );
            self.emit(Event::Download {
                view: self.id,
                id,
                state: DownloadState::Named { name, url, total },
            });
        }
        Ok(())
    }

    /// Reports a started download until it ends, also after its view has closed.
    pub(super) fn watch(self: &Rc<Self>, id: u64, operation: &ICoreWebView2DownloadOperation) {
        let (events, view) = (self.events.clone(), self.id);
        let mut last: Option<Instant> = None;
        let progress = BytesReceivedChangedEventHandler::create(Box::new(move |operation, _| {
            let Some(operation) = operation else { return Ok(()) };
            if last.is_some_and(|last| last.elapsed() < CHANGED_GAP) {
                return Ok(());
            }
            last = Some(Instant::now());
            let mut received = 0;
            // SAFETY: a COM call on the UI thread on the operation of this event; `received` is a local.
            unsafe { operation.BytesReceived(&mut received)? };
            let state = DownloadState::Running {
                received: u64::try_from(received).unwrap_or(0),
                total: total(&operation),
            };
            events(Event::Download { view, id, state });
            Ok(())
        }));
        let (events, weak) = (self.events.clone(), Rc::downgrade(self));
        let ended = StateChangedEventHandler::create(Box::new(move |operation, _| {
            let Some(operation) = operation else { return Ok(()) };
            let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
            let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE;
            // SAFETY: COM calls on the UI thread on the operation of this event; out values are locals.
            unsafe {
                operation.State(&mut state)?;
                let _ = operation.InterruptReason(&mut reason);
            }
            let state = match state {
                COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => DownloadState::Finished,
                COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED
                    if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED =>
                {
                    DownloadState::Cancelled
                }
                COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED => DownloadState::Failed,
                _ => return Ok(()),
            };
            if let Some(view) = weak.upgrade() {
                let done = view.downloads.borrow_mut().remove(&id);
                drop(done);
            }
            events(Event::Download { view, id, state });
            Ok(())
        }));
        let mut token = 0;
        // SAFETY: COM calls on the UI thread on an operation of this view; `token` is a local.
        let watched = unsafe {
            operation
                .add_BytesReceivedChanged(&progress, &mut token)
                .and_then(|()| operation.add_StateChanged(&ended, &mut token))
        };
        if watched.is_err() {
            // Without progress the download still runs; cancelling it is more honest than a silent file.
            // SAFETY: a COM call on the UI thread on an operation of this view.
            let _ = unsafe { operation.Cancel() };
        }
    }

    pub(super) fn save_download(self: &Rc<Self>, id: u64, to: Option<PathBuf>) {
        let (ask, operation) = {
            let mut downloads = self.downloads.borrow_mut();
            let Some(download) = downloads.get_mut(&id) else { return };
            (download.ask.take(), download.operation.clone())
        };
        let Some(ask) = ask else { return };
        match to {
            Some(to) => {
                ask.save(&to);
                self.watch(id, &operation);
            }
            None => {
                let gone = self.downloads.borrow_mut().remove(&id);
                drop(gone);
                // Dropping the question cancels the download.
                drop(ask);
                self.emit(Event::Download {
                    view: self.id,
                    id,
                    state: DownloadState::Cancelled,
                });
            }
        }
    }

    pub(super) fn cancel_download(self: &Rc<Self>, id: u64) {
        let waiting = self.downloads.borrow().get(&id).map(|download| download.ask.is_some());
        match waiting {
            Some(true) => self.save_download(id, None),
            Some(false) => {
                let operation = self
                    .downloads
                    .borrow()
                    .get(&id)
                    .map(|download| download.operation.clone());
                if let Some(operation) = operation {
                    // The state change reports `Cancelled`.
                    // SAFETY: a COM call on the UI thread on an operation of this view.
                    let _ = unsafe { operation.Cancel() };
                }
            }
            None => {}
        }
    }
}

fn total(operation: &ICoreWebView2DownloadOperation) -> Option<u64> {
    let mut total = 0;
    // SAFETY: a COM call on the UI thread; `total` is a local.
    unsafe { operation.TotalBytesToReceive(&mut total) }.ok()?;
    u64::try_from(total).ok().filter(|total| *total > 0)
}
