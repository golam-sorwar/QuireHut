//! The page as a file: on paper, as it is on the screen, or all of it in one picture. It goes the way of a download, so
//! the application chooses the place and the person sees what became of it. No page can start this.
use super::{later, page::Page};
use crate::{DownloadState, EngineView, Export};
use block2::RcBlock;
use objc2::{
    msg_send,
    rc::{Retained, Weak},
    runtime::ProtocolObject,
    sel, AnyThread, DefinedClass,
};
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSDeviceRGBColorSpace, NSGraphicsContext, NSImage, NSPDFImageRep,
    NSPrintInfo, NSPrintJobSavingURL, NSPrintOperation, NSPrintSaveJob,
};
use objc2_foundation::{NSCopying, NSData, NSDictionary, NSError, NSPoint, NSRect, NSSize, NSURL};
use std::{ffi::c_void, fs, path::PathBuf, ptr::null_mut, thread::JoinHandle};
use url::Url;

/// A picture of more would fill the memory of a small computer.
const MOST_PIXELS: f64 = 40e6;
const LONGEST_SIDE: f64 = 30_000.0;
/// Printing a page is what makes it load the pictures further down, so the first paper lacks them, or is empty. It is
/// printed again until it stops growing.
const MOST_PRINTS: u8 = 5;
const BETWEEN_PRINTS: f64 = 0.5;

pub(super) struct Made {
    what: Export,
    to: Option<PathBuf>,
    wanted: bool,
    prints: u8,
    size: u64,
    /// The one that the file is named after.
    page: (u64, Option<Url>),
}

impl Page {
    pub(super) fn export(&self, what: Export, view: &dyn EngineView) {
        let state = view.state();
        let Some(url) = state.url.filter(|_| !self.closed()) else {
            return;
        };
        let id = self.ivars().shared.number();
        let made = Made {
            what,
            to: None,
            wanted: true,
            prints: 0,
            size: 0,
            page: self.here(),
        };
        self.ivars().exports.borrow_mut().insert(id, made);
        let name = what.name(&state.title, &url);
        self.report(id, DownloadState::Named { name, url, total: None });
    }

    /// True when this number belongs to a file of this kind.
    pub(super) fn save_export(&self, id: u64, to: Option<&PathBuf>) -> bool {
        let what = {
            let here = self.here();
            let mut exports = self.ivars().exports.borrow_mut();
            let Some(made) = exports.get_mut(&id) else {
                return false;
            };
            // Nothing that is there already is written over.
            made.to = to.filter(|path| fs::symlink_metadata(path).is_err()).cloned();
            (made.to.is_some() && made.page == here).then_some(made.what)
        };
        match what {
            Some(Export::Pdf) => self.paper(id),
            Some(Export::View) => self.screen(id),
            Some(Export::Page) => self.whole(id),
            None => self.end_export(id, false),
        }
        true
    }

    pub(super) fn cancel_export(&self, id: u64) -> bool {
        let found = self
            .ivars()
            .exports
            .borrow_mut()
            .get_mut(&id)
            .map(|made| std::mem::take(&mut made.wanted));
        if found == Some(true) {
            self.report(id, DownloadState::Cancelled);
        }
        found.is_some()
    }

    /// Whatever is still on its way goes away when it arrives.
    pub(super) fn end_exports(&self) {
        for made in self.ivars().exports.borrow_mut().values_mut() {
            made.wanted = false;
        }
    }

    fn end_export(&self, id: u64, worked: bool) {
        let made = self.ivars().exports.borrow_mut().remove(&id);
        let Some(made) = made else { return };
        let there = |path: &PathBuf| fs::metadata(path).is_ok_and(|file| file.len() > 0);
        let good = worked && made.wanted && made.to.as_ref().is_some_and(there);
        if let (false, Some(path)) = (good, &made.to) {
            let _ = fs::remove_file(path);
        }
        if made.wanted {
            let state = if good {
                DownloadState::Finished
            } else {
                DownloadState::NotMade
            };
            self.report(id, state);
        }
    }

    /// The document, and its address, which some websites change without a new document.
    fn here(&self) -> (u64, Option<Url>) {
        let url = self.shown_address().map(|mut url| {
            url.set_fragment(None);
            url
        });
        (self.ivars().document.get(), url)
    }

    /// Where the file goes, as long as the page is still the one that it is named after.
    fn place_of(&self, id: u64) -> Option<PathBuf> {
        let here = self.here();
        let exports = self.ivars().exports.borrow();
        exports.get(&id).filter(|made| made.page == here)?.to.clone()
    }

    fn paper(&self, id: u64) {
        let view = &self.ivars().view;
        let to = self.ivars().exports.borrow().get(&id).and_then(|made| made.to.clone());
        let started = view
            .window()
            .zip(to.and_then(NSURL::from_file_path))
            .and_then(|(window, to)| {
                let info: Retained<NSPrintInfo> = NSPrintInfo::sharedPrintInfo().copy();
                // SAFETY: Called on the main thread. The key is a constant of the system that takes a file URL. WebKit has
                // nothing to print after its process ended, which the binding does not know. The end of the job comes once,
                // to a method of this class with these types, and takes the box back.
                unsafe {
                    info.setJobDisposition(NSPrintSaveJob);
                    info.dictionary()
                        .setObject_forKey(&to, ProtocolObject::from_ref(NSPrintJobSavingURL));
                    let job: Option<Retained<NSPrintOperation>> =
                        msg_send![&**view, printOperationWithPrintInfo: &*info];
                    let job = job?;
                    job.setShowsPrintPanel(false);
                    job.setShowsProgressPanel(false);
                    // Without a size the pages stay empty.
                    if let Some(paper) = job.view() {
                        paper.setFrame(view.bounds());
                    }
                    let context = Box::into_raw(Box::new((objc2::Message::retain(self), id)));
                    job.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
                        &window,
                        Some(self),
                        Some(sel!(paper:worked:context:)),
                        context.cast(),
                    );
                }
                Some(())
            });
        if started.is_none() {
            self.end_export(id, false);
        }
    }

    /// The system calls this on a thread of its own, so nothing but the address of the box is touched here.
    ///
    /// # Safety
    /// `context` comes from `paper`, and is used only once.
    pub(super) unsafe fn paper_done(worked: bool, context: *mut c_void) {
        let context = context as usize;
        // After the window has let go of the job.
        later(0.0, move || {
            // SAFETY: As above, and this runs on the main thread, where the box was made.
            let (page, id) = *unsafe { Box::from_raw(context as *mut (Retained<Self>, u64)) };
            let Some(to) = page.place_of(id).filter(|_| worked) else {
                return page.end_export(id, false);
            };
            let path = to.clone();
            let work = std::thread::spawn(move || fs::read(path).is_ok_and(|pdf| anything_on(&pdf)));
            wait(Weak::new(&page), id, to, work, Self::paper_read);
        });
    }

    /// Ends with a paper that has something on it and did not grow since the one before.
    fn paper_read(&self, id: u64, anything: bool) {
        let again = {
            let mut exports = self.ivars().exports.borrow_mut();
            let Some(made) = exports.get_mut(&id) else { return };
            let size = made
                .to
                .as_ref()
                .and_then(|path| fs::metadata(path).ok())
                .map_or(0, |file| file.len());
            let grew = size > made.size + made.size / 50;
            made.size = size;
            made.prints += 1;
            let again = made.wanted && (grew || !anything) && made.prints < MOST_PRINTS;
            again.then(|| made.to.clone()).flatten()
        };
        let Some(to) = again else {
            return self.end_export(id, anything);
        };
        let page = Weak::new(self);
        later(BETWEEN_PRINTS, move || match page.load() {
            Some(page) if !page.closed() && page.place_of(id).is_some() => page.paper(id),
            // The person went on. What is there can lack pictures.
            Some(page) => page.end_export(id, false),
            None => {
                let _ = fs::remove_file(to);
            }
        });
    }

    fn screen(&self, id: u64) {
        let page = Weak::new(self);
        let drawn = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
            let Some(page) = page.load() else { return };
            // SAFETY: WebKit passes a picture that is alive during this call, or nothing.
            let data = unsafe { image.as_ref() }.and_then(NSImage::TIFFRepresentation);
            page.draw(id, data);
        });
        // SAFETY: Called on the main thread. The block is copied.
        unsafe {
            self.ivars()
                .view
                .takeSnapshotWithConfiguration_completionHandler(None, &drawn)
        };
    }

    fn whole(&self, id: u64) {
        let page = Weak::new(self);
        let drawn = RcBlock::new(move |data: *mut NSData, _: *mut NSError| {
            let Some(page) = page.load() else { return };
            // SAFETY: WebKit passes data that is alive during this call, or nothing.
            page.draw(id, unsafe { Retained::retain(data) });
        });
        // SAFETY: Called on the main thread. The block is copied.
        unsafe {
            self.ivars()
                .view
                .createPDFWithConfiguration_completionHandler(None, &drawn)
        };
    }

    /// Writes the picture beside the window, because a long page takes a moment.
    fn draw(&self, id: u64, data: Option<Retained<NSData>>) {
        let (Some(data), Some(to)) = (data, self.place_of(id)) else {
            return self.end_export(id, false);
        };
        let (data, path) = (data.to_vec(), to.clone());
        let work = std::thread::spawn(move || picture(&data).is_some_and(|png| fs::write(path, png).is_ok()));
        wait(Weak::new(self), id, to, work, Self::end_export);
    }
}

fn wait(page: Weak<Page>, id: u64, to: PathBuf, work: JoinHandle<bool>, then: fn(&Page, u64, bool)) {
    later(0.05, move || {
        if !work.is_finished() {
            return wait(page, id, to, work, then);
        }
        let worked = work.join().unwrap_or(false);
        match page.load() {
            Some(page) => then(&page, id, worked),
            None => {
                let _ = fs::remove_file(to);
            }
        }
    });
}

/// A PNG of a picture, or of a page in a PDF. None when it would be too large to read anything on it.
fn picture(data: &[u8]) -> Option<Vec<u8>> {
    let data = NSData::with_bytes(data);
    let drawn = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &data).or_else(|| paint(&data))?;
    // SAFETY: PNG needs no properties.
    let png = unsafe { drawn.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) };
    Some(png?.to_vec())
}

fn paint(data: &NSData) -> Option<Retained<NSBitmapImageRep>> {
    let image = NSImage::initWithData(NSImage::alloc(), data)?;
    let NSSize { width, height } = image.size();
    if !(width >= 1.0 && height >= 1.0) {
        return None;
    }
    let scale = (MOST_PIXELS / (width * height))
        .sqrt()
        .min(LONGEST_SIDE / width.max(height))
        .min(2.0);
    if scale < 0.5 {
        return None;
    }
    canvas((width * scale) as usize, (height * scale) as usize, |all| {
        image.drawInRect(all);
    })
}

/// False when every page of a PDF is one even colour.
fn anything_on(pdf: &[u8]) -> bool {
    const SIDE: usize = 240;
    let Some(paper) = NSPDFImageRep::imageRepWithData(&NSData::with_bytes(pdf)) else {
        return false;
    };
    (0..paper.pageCount()).any(|page| {
        paper.setCurrentPage(page);
        let drawn = canvas(SIDE, SIDE, |all| {
            paper.drawInRect(all);
        });
        drawn.is_some_and(|drawn| {
            let dots = drawn.bitmapData();
            // SAFETY: `canvas` made this many bytes, and `drawn` keeps them alive.
            let dots = (!dots.is_null()).then(|| unsafe { std::slice::from_raw_parts(dots, SIDE * SIDE * 4) });
            dots.is_some_and(|dots| dots.as_chunks::<4>().0.iter().any(|dot| dot[..] != dots[..4]))
        })
    })
}

/// A picture that `draw` fills, with rows that touch each other.
fn canvas(width: usize, height: usize, draw: impl FnOnce(NSRect)) -> Option<Retained<NSBitmapImageRep>> {
    // SAFETY: Without planes the system makes and owns the memory. Eight bits for each of four parts of a colour.
    let drawn: Option<Retained<NSBitmapImageRep>> = unsafe {
        msg_send![NSBitmapImageRep::alloc(),
            initWithBitmapDataPlanes: null_mut::<*mut u8>(), pixelsWide: width as isize, pixelsHigh: height as isize,
            bitsPerSample: 8isize, samplesPerPixel: 4isize, hasAlpha: true, isPlanar: false,
            colorSpaceName: NSDeviceRGBColorSpace, bytesPerRow: (width * 4) as isize, bitsPerPixel: 32isize]
    };
    let drawn = drawn?;
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&drawn)?;
    NSGraphicsContext::setCurrentContext(Some(&context));
    draw(NSRect::new(NSPoint::ZERO, NSSize::new(width as f64, height as f64)));
    context.flushGraphics();
    NSGraphicsContext::setCurrentContext(None);
    Some(drawn)
}
