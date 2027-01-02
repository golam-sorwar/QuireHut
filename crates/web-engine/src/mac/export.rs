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
    NSBitmapImageFileType, NSBitmapImageRep, NSDeviceRGBColorSpace, NSGraphicsContext, NSImage, NSImageRep,
    NSPDFImageRep, NSPrintInfo, NSPrintJobSavingURL, NSPrintOperation, NSPrintSaveJob,
};
use objc2_foundation::{NSCopying, NSData, NSDictionary, NSError, NSPoint, NSRect, NSSize, NSURL};
use std::{
    ffi::{c_void, CStr, CString},
    fs,
    io::{self, Read, Seek, Write},
    os::fd::{AsRawFd, FromRawFd},
    os::unix::ffi::OsStrExt,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::Arc,
    thread::JoinHandle,
};
use tempfile::TempDir;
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
    pub to: Option<Arc<Destination>>,
    pub wanted: bool,
    prints: u8,
    size: usize,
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
        self.report(id, DownloadState::Saving { name, url });
    }

    /// True when this number belongs to a file of this kind.
    pub(super) fn save_export(&self, id: u64, to: Option<&PathBuf>) -> bool {
        let what = {
            let here = self.here();
            let mut exports = self.ivars().exports.borrow_mut();
            let Some(made) = exports.get_mut(&id) else {
                return false;
            };
            // Open Downloads once, before printing or taking a snapshot can yield to the window.
            made.to = to.and_then(|path| Destination::open(path.parent()?));
            (made.to.is_some() && made.page == here).then_some(made.what)
        };
        match what {
            Some(Export::Pdf) => self.paper(id),
            Some(Export::View) => self.screen(id),
            Some(Export::Page) => self.whole(id),
            None => self.end_export(id, None),
        }
        true
    }

    pub(super) fn cancel_export(&self, id: u64) -> bool {
        let wanted = {
            let mut exports = self.ivars().exports.borrow_mut();
            let Some(made) = exports.get_mut(&id) else { return false };
            let wanted = std::mem::take(&mut made.wanted);
            // Before the name reaches the application there is no job to clean up later.
            if made.to.is_none() {
                exports.remove(&id);
            }
            wanted
        };
        if wanted {
            self.report(id, DownloadState::Cancelled);
        }
        true
    }

    /// Whatever is still on its way goes away when it arrives.
    pub(super) fn end_exports(&self) {
        for made in self.ivars().exports.borrow_mut().values_mut() {
            made.wanted = false;
        }
    }

    fn end_export(&self, id: u64, output: Option<Output>) {
        let made = self.ivars().exports.borrow_mut().remove(&id);
        let Some(made) = made else { return };
        if made.wanted {
            let state = output
                .filter(|file| made.page == self.here() && file.mark())
                .map_or(DownloadState::NotMade, |file| DownloadState::Exported {
                    file: file.into(),
                });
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
    fn place_of(&self, id: u64) -> Option<Arc<Destination>> {
        let here = self.here();
        let exports = self.ivars().exports.borrow();
        exports
            .get(&id)
            .filter(|made| made.wanted && made.page == here)?
            .to
            .clone()
    }

    fn paper(&self, id: u64) {
        let view = &self.ivars().view;
        // The print system can replace an existing file. Give each attempt its own private folder.
        let Ok(folder) = tempfile::tempdir() else {
            return self.end_export(id, None);
        };
        let started = view
            .window()
            .zip(NSURL::from_file_path(folder.path().join("page.pdf")))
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
                    let context = Box::into_raw(Box::new((objc2::Message::retain(self), id, folder)));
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
            self.end_export(id, None);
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
            let (page, id, folder) = *unsafe { Box::from_raw(context as *mut (Retained<Self>, u64, TempDir)) };
            let Some(to) = page.place_of(id).filter(|_| worked) else {
                return page.end_export(id, None);
            };
            let Some((size, prints)) = page
                .ivars()
                .exports
                .borrow()
                .get(&id)
                .map(|made| (made.size, made.prints))
            else {
                return;
            };
            let work = std::thread::spawn(move || {
                let pdf = fs::read(folder.path().join("page.pdf")).ok()?;
                let anything = anything_on(&pdf);
                if (pdf.len() > size + size / 50 || !anything) && prints + 1 < MOST_PRINTS {
                    return Some(Rendered::Retry(pdf.len()));
                }
                if !anything {
                    return None;
                }
                stage(to, &pdf)
            });
            wait(Weak::new(&page), id, work);
        });
    }

    /// Ends with a paper that has something on it and did not grow since the one before.
    fn paper_again(&self, id: u64, size: usize) {
        {
            let mut exports = self.ivars().exports.borrow_mut();
            let Some(made) = exports.get_mut(&id) else { return };
            made.size = size;
            made.prints += 1;
        }
        let page = Weak::new(self);
        later(BETWEEN_PRINTS, move || match page.load() {
            Some(page) if !page.closed() && page.place_of(id).is_some() => page.paper(id),
            // The person went on. What is there can lack pictures.
            Some(page) => page.end_export(id, None),
            None => {}
        });
    }

    fn screen(&self, id: u64) {
        let view = &self.ivars().view;
        let size = view.convertRectToBacking(view.bounds()).size;
        if !fits(size.width.ceil(), size.height.ceil()) {
            return self.end_export(id, None);
        }
        let page = Weak::new(self);
        let drawn = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
            let Some(page) = page.load() else { return };
            // SAFETY: WebKit passes a picture that is alive during this call, or nothing.
            let data = unsafe { image.as_ref() }.and_then(snapshot);
            page.draw(id, data, picture);
        });
        // SAFETY: Called on the main thread. The block is copied.
        unsafe { view.takeSnapshotWithConfiguration_completionHandler(None, &drawn) };
    }

    fn whole(&self, id: u64) {
        let page = Weak::new(self);
        let drawn = RcBlock::new(move |data: *mut NSData, _: *mut NSError| {
            let Some(page) = page.load() else { return };
            // SAFETY: WebKit passes data that is alive during this call, or nothing.
            page.draw(id, unsafe { Retained::retain(data) }, paint);
        });
        // SAFETY: Called on the main thread. The block is copied.
        unsafe {
            self.ivars()
                .view
                .createPDFWithConfiguration_completionHandler(None, &drawn)
        };
    }

    /// Writes the picture beside the window, because a long page takes a moment.
    fn draw(&self, id: u64, data: Option<Retained<NSData>>, encode: fn(&[u8]) -> Option<Vec<u8>>) {
        let (Some(data), Some(to)) = (data, self.place_of(id)) else {
            return self.end_export(id, None);
        };
        let data = data.to_vec();
        let work = std::thread::spawn(move || stage(to, &encode(&data)?));
        wait(Weak::new(self), id, work);
    }
}

enum Rendered {
    Retry(usize),
    Ready(Output),
}

#[derive(Debug)]
pub(super) struct Destination {
    path: PathBuf,
    handle: fs::File,
}

impl Destination {
    fn open(path: &Path) -> Option<Arc<Self>> {
        let handle = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(path)
            .ok()?;
        Some(Arc::new(Self {
            path: path.into(),
            handle,
        }))
    }
}

const PAGE: &CStr = c"page";

fn stage(to: Arc<Destination>, bytes: &[u8]) -> Option<Rendered> {
    // SAFETY: The random number only chooses a name. mkdirat refuses any existing entry.
    let leaf = format!(".quirehut-{:08x}{:08x}", unsafe { libc::arc4random() }, unsafe {
        libc::arc4random()
    });
    let name = CString::new(leaf.as_bytes()).ok()?;
    let parent = to.handle.as_raw_fd();
    // SAFETY: The directory stays open and the name is one terminated component.
    if unsafe { libc::mkdirat(parent, name.as_ptr(), 0o700) } != 0 {
        return None;
    }
    let handle = open_in(&to.handle, &name, libc::O_DIRECTORY | libc::O_RDONLY)?;
    let folder = EmptyFolder {
        handle,
        path: to.path.join(leaf),
        name,
        to,
    };
    let meta = folder.handle.metadata().ok()?;
    // SAFETY: geteuid takes no arguments and has no preconditions.
    if meta.mode() & 0o077 != 0 || meta.uid() != unsafe { libc::geteuid() } {
        return None;
    }
    let mut file = Output(
        open_in(&folder.handle, PAGE, libc::O_CREAT | libc::O_EXCL | libc::O_RDWR)?,
        folder,
    );
    file.0.write_all(bytes).ok()?;
    file.0.sync_all().ok()?;
    file.verified(bytes)
}

fn open_in(parent: &fs::File, name: &CStr, flags: i32) -> Option<fs::File> {
    // SAFETY: Each name is a single terminated component. A successful call gives us the descriptor to close.
    unsafe {
        let fd = libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            0o600,
        );
        (fd >= 0).then(|| fs::File::from_raw_fd(fd))
    }
}

/// Never recursively remove a directory by name in Downloads, even on cancellation.
#[derive(Debug)]
struct EmptyFolder {
    path: PathBuf,
    handle: fs::File,
    name: CString,
    to: Arc<Destination>,
}

impl Drop for EmptyFolder {
    fn drop(&mut self) {
        if same_entry(&self.to.handle, &self.name, &self.handle) {
            // SAFETY: The original parent stays open. Only the empty directory can be removed.
            unsafe { libc::unlinkat(self.to.handle.as_raw_fd(), self.name.as_ptr(), libc::AT_REMOVEDIR) };
        }
    }
}

fn same(file: &fs::File, path: &Path) -> bool {
    let (Ok(saved), Ok(now)) = (file.metadata(), fs::symlink_metadata(path)) else {
        return false;
    };
    (saved.dev(), saved.ino()) == (now.dev(), now.ino())
}

/// The queued result owns its file and drops it before its private directory.
#[derive(Debug)]
pub struct Output(fs::File, EmptyFolder);

fn same_entry(parent: &fs::File, name: &CStr, file: &fs::File) -> bool {
    let mut found = std::mem::MaybeUninit::uninit();
    // SAFETY: The folder and name live through the call. Only a successful stat fills the buffer.
    let found = unsafe {
        if libc::fstatat(
            parent.as_raw_fd(),
            name.as_ptr(),
            found.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        ) != 0
        {
            return false;
        }
        found.assume_init()
    };
    file.metadata()
        .is_ok_and(|saved| saved.dev() == found.st_dev as u64 && saved.ino() == found.st_ino)
}

impl Output {
    fn verified(mut self, bytes: &[u8]) -> Option<Rendered> {
        self.0.rewind().ok()?;
        let mut buffer = [0; 64 * 1024];
        for expected in bytes.chunks(buffer.len()) {
            let actual = &mut buffer[..expected.len()];
            self.0.read_exact(actual).ok()?;
            if actual != expected {
                return None;
            }
        }
        (self.0.read(&mut buffer[..1]).ok()? == 0).then_some(Rendered::Ready(self))
    }

    pub fn file(&self) -> &fs::File {
        &self.0
    }

    fn mark(&self) -> bool {
        // WebKit does not mark a print or snapshot. Use a file reference so a rename cannot redirect the mark.
        let Some(file) = NSURL::from_file_path(self.1.path.join("page")).and_then(|url| url.fileReferenceURL()) else {
            return false;
        };
        if !self
            .file()
            .metadata()
            .is_ok_and(|saved| saved.len() > 0 && saved.nlink() == 1)
            || !file.to_file_path().is_some_and(|path| same(self.file(), &path))
            || !super::downloads::write_mark(&file)
        {
            return false;
        }
        // SAFETY: The file stays open and this only asks for the size of the attribute.
        unsafe {
            libc::fgetxattr(
                self.file().as_raw_fd(),
                c"com.apple.quarantine".as_ptr(),
                null_mut(),
                0,
                0,
                0,
            ) > 0
        }
    }

    /// The only public name is the finished file. Each collision requires another check.
    pub fn publish(&self, to: &Path) -> io::Result<()> {
        if to.parent() != Some(&self.1.to.path)
            || !same(&self.1.to.handle, &self.1.to.path)
            || !same_entry(&self.1.handle, PAGE, self.file())
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let target = CString::new(to.file_name().ok_or(io::ErrorKind::InvalidData)?.as_bytes())?;
        // SAFETY: Both names are terminated and the directory stays open for the call.
        if unsafe {
            libc::linkat(
                self.1.handle.as_raw_fd(),
                PAGE.as_ptr(),
                self.1.to.handle.as_raw_fd(),
                target.as_ptr(),
                0,
            )
        } == 0
        {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        if same_entry(&self.1.handle, PAGE, self.file()) {
            // SAFETY: The checked name has no separator and the original directory is still open.
            unsafe { libc::unlinkat(self.1.handle.as_raw_fd(), PAGE.as_ptr(), 0) };
        }
    }
}

fn wait(page: Weak<Page>, id: u64, work: JoinHandle<Option<Rendered>>) {
    later(0.05, move || {
        if !work.is_finished() {
            return wait(page, id, work);
        }
        let Some(page) = page.load() else { return };
        match work.join().ok().flatten() {
            Some(Rendered::Retry(size)) => page.paper_again(id, size),
            Some(Rendered::Ready(output)) => page.end_export(id, Some(output)),
            None => page.end_export(id, None),
        }
    });
}

fn fits(width: f64, height: f64) -> bool {
    (1.0..=LONGEST_SIDE).contains(&width) && (1.0..=LONGEST_SIDE).contains(&height) && width * height <= MOST_PIXELS
}

fn fits_rep(rep: &NSImageRep) -> bool {
    fits(rep.pixelsWide() as f64, rep.pixelsHigh() as f64)
}

fn snapshot(image: &NSImage) -> Option<Retained<NSData>> {
    // The view may have moved to another display. TIFF includes all resolutions, not just the size in points.
    let reps = image.representations();
    if reps.is_empty() || !(0..reps.len()).all(|i| fits_rep(&reps.objectAtIndex(i))) {
        return None;
    }
    image.TIFFRepresentation()
}

fn picture(data: &[u8]) -> Option<Vec<u8>> {
    let drawn = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &NSData::with_bytes(data))?;
    png(&drawn)
}

fn png(drawn: &NSBitmapImageRep) -> Option<Vec<u8>> {
    if !fits_rep(drawn) {
        return None;
    }
    // SAFETY: PNG needs no properties.
    let png = unsafe { drawn.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) };
    Some(png?.to_vec())
}

/// Whole pages arrive as PDF. Choose the scale before asking for a bitmap.
fn paint(data: &[u8]) -> Option<Vec<u8>> {
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(data))?;
    let (width, height) = scaled_size(image.size())?;
    let drawn = canvas(width, height, |all| image.drawInRect(all))?;
    png(&drawn)
}

fn scaled_size(NSSize { width, height }: NSSize) -> Option<(usize, usize)> {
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
    let width = (width * scale).floor();
    let height = (height * scale).floor();
    fits(width, height).then_some((width as usize, height as usize))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_visible_picture_cannot_exceed_the_side_limit_even_at_low_resolution() {
        let edge = canvas(30_000, 1, |_| {}).unwrap();
        let too_wide = canvas(30_001, 1, |_| {}).unwrap();
        assert!(picture(&edge.TIFFRepresentation().unwrap().to_vec()).is_some());
        assert!(picture(&too_wide.TIFFRepresentation().unwrap().to_vec()).is_none());
    }

    #[test]
    fn every_resolution_must_fit_before_a_snapshot_becomes_a_tiff() {
        let image = NSImage::initWithSize(NSImage::alloc(), NSSize::new(1.0, 1.0));
        image.addRepresentation(&canvas(1, 1, |_| {}).unwrap());
        assert!(snapshot(&image).is_some());
        image.addRepresentation(&canvas(1, 30_001, |_| {}).unwrap());
        assert!(snapshot(&image).is_none());
    }

    #[test]
    fn whole_pages_are_scaled_to_fit_without_making_an_empty_bitmap() {
        assert!(fits(8_000.0, 5_000.0));
        assert!(!fits(8_000.0, 5_001.0));
        assert_eq!(scaled_size(NSSize::new(800.0, 600.0)), Some((1600, 1200)));
        assert_eq!(scaled_size(NSSize::new(16_000.0, 10_000.0)), Some((8000, 5000)));
        assert_eq!(scaled_size(NSSize::new(100.0, 60_000.0)), Some((50, 30_000)));
        assert_eq!(scaled_size(NSSize::new(100.0, 60_001.0)), None);
        assert_eq!(scaled_size(NSSize::new(1.0, 60_000.0)), None);
    }

    #[test]
    fn a_short_long_or_changed_copy_is_discarded_before_publication() {
        let folder = tempfile::tempdir().unwrap();
        let expected = vec![7; 64 * 1024 + 1];
        let len = expected.len() as u64;
        for size in [len - 1, len + 1, len] {
            let Some(Rendered::Ready(mut output)) = stage(Destination::open(folder.path()).unwrap(), &expected) else {
                panic!()
            };
            output.0.set_len(size).unwrap();
            if size == len {
                output.0.seek(io::SeekFrom::End(-1)).unwrap();
                output.0.write_all(&[8]).unwrap();
            }
            output.0.sync_all().unwrap();
            assert!(output.verified(&expected).is_none());
            assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn a_replacement_is_neither_published_nor_removed_when_an_export_finishes() {
        let folder = tempfile::tempdir().unwrap();
        let to = folder.path().join("page.pdf");
        let Some(Rendered::Ready(output)) = stage(Destination::open(folder.path()).unwrap(), b"page") else {
            panic!()
        };
        let path = output.1.path.join("page");
        fs::rename(&path, folder.path().join("moved")).unwrap();
        fs::write(&path, b"mine").unwrap();
        assert!(output.publish(&to).is_err());
        drop(output);
        assert!(!to.exists());
        assert_eq!(fs::read(&path).unwrap(), b"mine");
    }

    #[test]
    fn cancelling_a_result_leaves_a_replacement_folder_alone() {
        let folder = tempfile::tempdir().unwrap();
        let Some(Rendered::Ready(output)) = stage(Destination::open(folder.path()).unwrap(), b"page") else {
            panic!()
        };
        let path = output.1.path.clone();
        fs::rename(&path, folder.path().join("moved")).unwrap();
        fs::create_dir(&path).unwrap();
        fs::write(path.join("other"), b"mine").unwrap();
        drop(output);
        assert_eq!(fs::read(path.join("other")).unwrap(), b"mine");
        assert_eq!(fs::read_dir(folder.path().join("moved")).unwrap().count(), 0);
    }

    #[test]
    fn a_redirected_downloads_folder_never_receives_a_saved_page() {
        let root = tempfile::tempdir().unwrap();
        let downloads = root.path().join("Downloads");
        fs::create_dir(&downloads).unwrap();
        let Some(Rendered::Ready(output)) = stage(Destination::open(&downloads).unwrap(), b"page") else {
            panic!()
        };
        fs::rename(&downloads, root.path().join("original")).unwrap();
        std::os::unix::fs::symlink(root.path(), &downloads).unwrap();
        assert!(output.publish(&downloads.join("page.pdf")).is_err());
        drop(output);
        assert!(!root.path().join("page.pdf").exists());
        assert_eq!(fs::read_dir(root.path().join("original")).unwrap().count(), 0);
    }
}
