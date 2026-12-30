//! Screenshots made through ScreenCaptureKit, with the system tool for older systems.
use crate::capture::engine::{self, Still};
use crate::capture::NativeShotRequest;
use block2::RcBlock;
use dispatch2::DispatchQueue;
use ff_broker::Broker;
use ff_core::capture::{CaptureAbility, CaptureSource, CaptureSourceKind, CaptureState, StillAsk};
use ff_core::{Area, FfError, Result};
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{msg_send, AnyThread, DefinedClass};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGDirectDisplayID, CGDisplayBounds, CGDisplayCopyDisplayMode,
    CGDisplayMode, CGDisplayPixelsHigh, CGDisplayPixelsWide, CGImage, CGImageAlphaInfo, CGMainDisplayID,
    CGPreflightScreenCaptureAccess,
};
use objc2_core_media::CMSampleBuffer;
use objc2_foundation::{NSArray, NSError, NSProcessInfo};
use objc2_screen_capture_kit::{
    SCContentFilter, SCDisplay, SCScreenshotManager, SCShareableContent, SCStream, SCStreamConfiguration,
    SCStreamOutput, SCStreamOutputType, SCWindow,
};
use std::ffi::c_void;
use std::sync::{mpsc, Mutex};
use std::time::Duration;

const BGRA: u32 = u32::from_be_bytes(*b"BGRA");
const WAIT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Backend {
    Tool,
    Stream,
    ScreenshotManager,
}

pub(crate) fn backend_for(major: i64, minor: i64, _patch: i64) -> Backend {
    if major >= 14 {
        Backend::ScreenshotManager
    } else if major > 12 || (major == 12 && minor >= 3) {
        Backend::Stream
    } else {
        Backend::Tool
    }
}

fn os_version() -> (i64, i64, i64) {
    let version = NSProcessInfo::processInfo().operatingSystemVersion();
    (
        version.majorVersion as i64,
        version.minorVersion as i64,
        version.patchVersion as i64,
    )
}

pub(crate) fn backend() -> Backend {
    let (major, minor, patch) = os_version();
    backend_for(major, minor, patch)
}

pub(crate) fn application_authorized() -> bool {
    CGPreflightScreenCaptureAccess()
}

pub(crate) fn ability_for(backend: Backend, authorized: bool, tool: bool) -> CaptureAbility {
    if backend == Backend::Tool && !tool {
        return engine::ability(CaptureState::No, "missing");
    }
    if !authorized {
        return engine::ability(CaptureState::Ask, "permission");
    }
    engine::ability(CaptureState::Yes, "ready")
}

fn permission_needed() -> FfError {
    FfError::invalid("screen recording permission is needed")
}

fn refusal_reason(code: i64) -> Option<&'static str> {
    match code {
        -3801 | -3803 => Some("permission"),
        _ => None,
    }
}

fn ns_error(error: &NSError) -> FfError {
    if refusal_reason(error.code() as i64).is_some() {
        permission_needed()
    } else {
        FfError::invalid("screen capture failed")
    }
}

fn recv<T>(rx: mpsc::Receiver<T>, what: &str) -> Result<T> {
    rx.recv_timeout(WAIT).map_err(|_| FfError::invalid(what))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RawImage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

pub(crate) fn bgra_to_rgba(width: u32, height: u32, bytes_per_row: usize, data: &[u8]) -> Result<Vec<u8>> {
    if width == 0 || height == 0 || width > 100_000 || height > 100_000 {
        return Err(FfError::invalid("the screen picture is out of range"));
    }
    let row_bytes = (width as usize)
        .checked_mul(4)
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    if bytes_per_row < row_bytes {
        return Err(FfError::invalid("the screen picture is out of range"));
    }
    let needed = bytes_per_row
        .checked_mul(height as usize)
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    if data.len() < needed {
        return Err(FfError::damaged("the screenshot could not be read"));
    }
    let total = row_bytes
        .checked_mul(height as usize)
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    let mut out = Vec::with_capacity(total);
    for row in 0..height as usize {
        let start = row * bytes_per_row;
        for px in data[start..start + row_bytes].chunks_exact(4) {
            out.push(px[2]);
            out.push(px[1]);
            out.push(px[0]);
            out.push(px[3]);
        }
    }
    Ok(out)
}

pub(crate) fn unpremultiply_rgba(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let alpha = px[3] as u32;
        if alpha == 0 || alpha == 255 {
            continue;
        }
        for channel in &mut px[..3] {
            let value = (*channel as u32 * 255 + alpha / 2) / alpha;
            *channel = value.min(255) as u8;
        }
    }
}

fn crop_rgba(width: u32, height: u32, rgba: &[u8], x: i64, y: i64, w: i64, h: i64) -> Result<(u32, u32, Vec<u8>)> {
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(width as i64);
    let y1 = (y + h).min(height as i64);
    if x1 <= x0 || y1 <= y0 {
        return Err(FfError::invalid("the selected area is empty"));
    }
    let cw = (x1 - x0) as usize;
    let ch = (y1 - y0) as usize;
    let mut out = Vec::with_capacity(cw * ch * 4);
    for row in y0 as usize..y1 as usize {
        let start = (row * width as usize + x0 as usize) * 4;
        out.extend_from_slice(&rgba[start..start + cw * 4]);
    }
    Ok((cw as u32, ch as u32, out))
}

fn validate_area(area: Option<&Area>) -> Result<()> {
    let Some(area) = area else {
        return Ok(());
    };
    let fits = [area.x, area.y, area.w, area.h].iter().all(|v| v.is_finite())
        && area.w > 0.0
        && area.h > 0.0
        && area.w <= 100_000.0
        && area.h <= 100_000.0
        && area.x.abs() <= 1_000_000.0
        && area.y.abs() <= 1_000_000.0;
    if fits {
        Ok(())
    } else {
        Err(FfError::invalid("the selected area is out of range"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DisplayGeometry {
    pub id: u32,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub pixel_width: u32,
    pub pixel_height: u32,
}

pub(crate) fn display_scale(frame_width: f64, pixel_width: u32) -> f32 {
    if frame_width.is_finite() && frame_width > 0.0 && pixel_width > 0 {
        let scale = pixel_width as f64 / frame_width;
        if scale.is_finite() && (0.1..=20.0).contains(&scale) {
            return scale as f32;
        }
    }
    1.0
}

pub(crate) fn display_source(index: usize, geometry: DisplayGeometry) -> Result<CaptureSource> {
    let scale = display_scale(geometry.width, geometry.pixel_width);
    let width = if geometry.pixel_width > 0 {
        geometry.pixel_width
    } else {
        (geometry.width * scale as f64).round().max(1.0) as u32
    };
    let height = if geometry.pixel_height > 0 {
        geometry.pixel_height
    } else {
        (geometry.height * scale as f64).round().max(1.0) as u32
    };
    let source = CaptureSource {
        id: format!("display-{index}"),
        kind: CaptureSourceKind::Screen,
        name: format!("Display {index}"),
        width,
        height,
        scale,
        x: (geometry.x * scale as f64).round() as i32,
        y: (geometry.y * scale as f64).round() as i32,
    };
    source.check()?;
    Ok(source)
}

fn scale_at_point(displays: &[DisplayGeometry], x: f64, y: f64, main_id: u32) -> f32 {
    for display in displays {
        if x >= display.x && x < display.x + display.width && y >= display.y && y < display.y + display.height {
            return display_scale(display.width, display.pixel_width);
        }
    }
    displays
        .iter()
        .find(|display| display.id == main_id)
        .or_else(|| displays.first())
        .map(|display| display_scale(display.width, display.pixel_width))
        .unwrap_or(1.0)
}

fn window_placement(x: f64, y: f64, width: f64, height: f64, scale: f32) -> (i32, i32, u32, u32) {
    let scale = scale as f64;
    (
        (x * scale).round() as i32,
        (y * scale).round() as i32,
        (width * scale).round().max(1.0) as u32,
        (height * scale).round().max(1.0) as u32,
    )
}

#[derive(Debug, Clone)]
struct WindowInfo {
    id: u32,
    owner_pid: Option<i32>,
    on_screen: bool,
    layer: i64,
    title: String,
    app: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

pub(crate) fn window_is_offered(
    own_pid: i32,
    owner_pid: Option<i32>,
    on_screen: bool,
    layer: i64,
    width: f64,
    height: f64,
) -> bool {
    on_screen
        && layer == 0
        && matches!(owner_pid, Some(pid) if pid != own_pid)
        && width.is_finite()
        && height.is_finite()
        && width > 0.0
        && height > 0.0
        && width <= 100_000.0
        && height <= 100_000.0
}

fn window_info(window: &SCWindow) -> WindowInfo {
    // SAFETY: `window` is a live window from ScreenCaptureKit's shareable content.
    unsafe {
        let app = window.owningApplication();
        let (owner_pid, app_name) = match app.as_ref() {
            Some(app) => (Some(app.processID() as i32), app.applicationName().to_string()),
            None => (None, String::new()),
        };
        let frame = window.frame();
        WindowInfo {
            id: window.windowID() as u32,
            owner_pid,
            on_screen: window.isOnScreen(),
            layer: window.windowLayer() as i64,
            title: window.title().map(|title| title.to_string()).unwrap_or_default(),
            app: app_name,
            x: frame.origin.x,
            y: frame.origin.y,
            width: frame.size.width,
            height: frame.size.height,
        }
    }
}

fn window_source(info: &WindowInfo, displays: &[DisplayGeometry], main_id: u32) -> Result<CaptureSource> {
    let center_x = info.x + info.width / 2.0;
    let center_y = info.y + info.height / 2.0;
    let scale = scale_at_point(displays, center_x, center_y, main_id);
    let (x, y, width, height) = window_placement(info.x, info.y, info.width, info.height, scale);
    let name = if !info.title.trim().is_empty() {
        info.title.trim().to_owned()
    } else if !info.app.trim().is_empty() {
        info.app.trim().to_owned()
    } else {
        "Window".to_owned()
    };
    let source = CaptureSource {
        id: format!("window-{}", info.id),
        kind: CaptureSourceKind::Window,
        name,
        width,
        height,
        scale,
        x,
        y,
    };
    source.check()?;
    Ok(source)
}

fn display_geometry(id: CGDirectDisplayID) -> DisplayGeometry {
    let bounds = CGDisplayBounds(id);
    let (pixel_width, pixel_height) = match CGDisplayCopyDisplayMode(id) {
        Some(mode) => (
            CGDisplayMode::pixel_width(Some(&mode)),
            CGDisplayMode::pixel_height(Some(&mode)),
        ),
        None => (CGDisplayPixelsWide(id), CGDisplayPixelsHigh(id)),
    };
    DisplayGeometry {
        id,
        x: bounds.origin.x,
        y: bounds.origin.y,
        width: bounds.size.width,
        height: bounds.size.height,
        pixel_width: pixel_width.min(u32::MAX as usize) as u32,
        pixel_height: pixel_height.min(u32::MAX as usize) as u32,
    }
}

fn ordered_displays(content: &SCShareableContent) -> Vec<(Retained<SCDisplay>, DisplayGeometry)> {
    let main = CGMainDisplayID();
    // SAFETY: `content` is live shareable content and each display object belongs to it.
    let raw_displays = unsafe { content.displays().to_vec() };
    let mut list: Vec<(Retained<SCDisplay>, DisplayGeometry)> = raw_displays
        .into_iter()
        .map(|display| {
            // SAFETY: The display is a live object from shareable content.
            let id = unsafe { display.displayID() as u32 };
            (display, display_geometry(id))
        })
        .collect();
    list.sort_by(|a, b| {
        (a.1.id != main)
            .cmp(&(b.1.id != main))
            .then_with(|| a.1.x.total_cmp(&b.1.x))
            .then_with(|| a.1.y.total_cmp(&b.1.y))
            .then_with(|| a.1.id.cmp(&b.1.id))
    });
    list
}

fn sources_from_content(content: &SCShareableContent) -> Result<Vec<CaptureSource>> {
    let own_pid = std::process::id() as i32;
    let main = CGMainDisplayID();
    let displays = ordered_displays(content);
    let geometry: Vec<DisplayGeometry> = displays.iter().map(|(_, geom)| *geom).collect();
    let mut sources = Vec::new();
    for (position, (_, geom)) in displays.iter().enumerate() {
        if let Ok(source) = display_source(position + 1, *geom) {
            sources.push(source);
        }
    }
    // SAFETY: `content` is live shareable content and its windows are live objects.
    let windows = unsafe { content.windows().to_vec() };
    let mut window_infos: Vec<WindowInfo> = windows.iter().map(|window| window_info(window)).collect();
    window_infos.sort_by(|a, b| {
        a.app
            .to_lowercase()
            .cmp(&b.app.to_lowercase())
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });
    for info in window_infos {
        if !window_is_offered(
            own_pid,
            info.owner_pid,
            info.on_screen,
            info.layer,
            info.width,
            info.height,
        ) {
            continue;
        }
        if let Ok(source) = window_source(&info, &geometry, main) {
            sources.push(source);
        }
    }
    Ok(sources)
}

pub(crate) fn sources() -> Result<Vec<CaptureSource>> {
    if backend() == Backend::Tool {
        return sources_without_kit();
    }
    if !application_authorized() {
        return Err(permission_needed());
    }
    let content = shareable_content()?;
    sources_from_content(&content)
}

fn sources_without_kit() -> Result<Vec<CaptureSource>> {
    let mut ids = [0u32; 32];
    let mut count = 0u32;
    // SAFETY: The array holds 32 identifiers and the count pointer is valid for the call.
    let error = unsafe { objc2_core_graphics::CGGetActiveDisplayList(32, ids.as_mut_ptr(), &mut count) };
    if error.0 != 0 {
        return Err(FfError::invalid("the screen list is unavailable"));
    }
    let main = CGMainDisplayID();
    let mut geometry: Vec<DisplayGeometry> = ids[..count.min(32) as usize]
        .iter()
        .map(|id| display_geometry(*id))
        .collect();
    geometry.sort_by(|a, b| {
        (a.id != main)
            .cmp(&(b.id != main))
            .then_with(|| a.x.total_cmp(&b.x))
            .then_with(|| a.y.total_cmp(&b.y))
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut sources = Vec::new();
    for (position, geom) in geometry.into_iter().enumerate() {
        if let Ok(source) = display_source(position + 1, geom) {
            sources.push(source);
        }
    }
    Ok(sources)
}

fn shareable_content() -> Result<Retained<SCShareableContent>> {
    let (tx, rx) = mpsc::sync_channel(1);
    let block = RcBlock::new(move |content: *mut SCShareableContent, error: *mut NSError| {
        let result = if !error.is_null() {
            // SAFETY: ScreenCaptureKit passes a valid error for the duration of the callback.
            Err(ns_error(unsafe { &*error }))
        } else {
            // SAFETY: The callback hands over a +1 reference to the content.
            unsafe { Retained::retain(content) }
                .map(Ok)
                .unwrap_or_else(|| Err(FfError::invalid("the screen list is unavailable")))
        };
        let _ = tx.send(result);
    });
    // SAFETY: The completion block is kept alive until the call returns and the callback runs on an internal queue.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            true, true, &block,
        );
    }
    recv(rx, "the screen list did not answer")?
}

fn own_windows(content: &SCShareableContent) -> Vec<Retained<SCWindow>> {
    let own_pid = std::process::id() as i32;
    // SAFETY: `content` is live shareable content and its windows are live objects.
    unsafe { content.windows().to_vec() }
        .into_iter()
        .filter(|window| {
            // SAFETY: The window and its owning application stay alive while retained.
            unsafe {
                window
                    .owningApplication()
                    .is_some_and(|app| app.processID() as i32 == own_pid)
            }
        })
        .collect()
}

fn display_filter(display: &SCDisplay, own: &[Retained<SCWindow>]) -> Retained<SCContentFilter> {
    let excluded = NSArray::from_retained_slice(own);
    // SAFETY: The display and excluded windows are live objects from the shareable content.
    unsafe { SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), display, &excluded) }
}

fn window_filter(window: &SCWindow) -> Retained<SCContentFilter> {
    // SAFETY: A desktop independent window filter captures only that window and whatever covers it.
    unsafe { SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), window) }
}

fn configuration(width: u32, height: u32, ask: &StillAsk, is_window: bool) -> Retained<SCStreamConfiguration> {
    // SAFETY: The configuration is a new Objective-C object with no shared state.
    let config = unsafe { SCStreamConfiguration::new() };
    // SAFETY: The configuration is exclusively owned here and its properties accept these values.
    unsafe {
        config.setWidth(width as usize);
        config.setHeight(height as usize);
        config.setPixelFormat(BGRA);
        config.setShowsCursor(ask.pointer);
        if is_window {
            config.setIgnoreShadowsSingleWindow(!ask.shadow);
        } else {
            config.setIgnoreShadowsDisplay(!ask.shadow);
        }
    }
    config
}

fn screenshot_manager(filter: &SCContentFilter, config: &SCStreamConfiguration) -> Result<RawImage> {
    let (tx, rx) = mpsc::sync_channel(1);
    let block = RcBlock::new(move |image: *mut CGImage, error: *mut NSError| {
        let result = if !error.is_null() {
            // SAFETY: ScreenCaptureKit passes a valid error for the duration of the callback.
            Err(ns_error(unsafe { &*error }))
        } else if image.is_null() {
            Err(FfError::damaged("the screenshot could not be read"))
        } else {
            // SAFETY: The image is valid for the callback and copied before it returns.
            cg_image_to_rgba(unsafe { &*image })
        };
        let _ = tx.send(result);
    });
    // SAFETY: The completion block is kept alive until the call returns and the callback copies the image.
    unsafe {
        SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(filter, config, Some(&block));
    }
    recv(rx, "the screenshot did not answer")?
}

fn cg_image_to_rgba(image: &CGImage) -> Result<RawImage> {
    let width = CGImage::width(Some(image));
    let height = CGImage::height(Some(image));
    if width == 0 || height == 0 || width > 100_000 || height > 100_000 {
        return Err(FfError::invalid("the screen picture is out of range"));
    }
    let row_bytes = width
        .checked_mul(4)
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    let len = row_bytes
        .checked_mul(height)
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    let mut rgba = vec![0u8; len];
    let space = CGColorSpace::new_device_rgb().ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    let bitmap_info = CGImageAlphaInfo::PremultipliedLast.0;
    // SAFETY: `rgba` has room for `height` rows of `row_bytes`, and the context stops using it when dropped.
    let context = unsafe {
        CGBitmapContextCreate(
            rgba.as_mut_ptr().cast::<c_void>(),
            width,
            height,
            8,
            row_bytes,
            Some(&space),
            bitmap_info,
        )
    }
    .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    let rect = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(width as f64, height as f64));
    CGContext::draw_image(Some(&context), rect, Some(image));
    drop(context);
    unpremultiply_rgba(&mut rgba);
    Ok(RawImage {
        width: width as u32,
        height: height as u32,
        rgba,
    })
}

#[link(name = "CoreMedia", kind = "framework")]
extern "C" {
    fn CMSampleBufferGetImageBuffer(sample: *const CMSampleBuffer) -> *mut c_void;
}

#[link(name = "CoreVideo", kind = "framework")]
extern "C" {
    fn CVPixelBufferLockBaseAddress(buffer: *mut c_void, flags: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(buffer: *mut c_void, flags: u64) -> i32;
    fn CVPixelBufferGetBaseAddress(buffer: *mut c_void) -> *mut c_void;
    fn CVPixelBufferGetBytesPerRow(buffer: *mut c_void) -> usize;
    fn CVPixelBufferGetWidth(buffer: *mut c_void) -> usize;
    fn CVPixelBufferGetHeight(buffer: *mut c_void) -> usize;
    fn CVPixelBufferGetPixelFormatType(buffer: *mut c_void) -> u32;
}

struct PixelBufferGuard {
    buffer: *mut c_void,
}

impl Drop for PixelBufferGuard {
    fn drop(&mut self) {
        // SAFETY: The buffer was locked with CVPixelBufferLockBaseAddress before this guard was made.
        unsafe {
            CVPixelBufferUnlockBaseAddress(self.buffer, 0);
        }
    }
}

fn sample_buffer_to_rgba(sample: &CMSampleBuffer) -> Result<RawImage> {
    // SAFETY: The sample buffer stays alive during this call.
    let buffer = unsafe { CMSampleBufferGetImageBuffer(sample as *const CMSampleBuffer) };
    if buffer.is_null() {
        return Err(FfError::damaged("the screen frame could not be read"));
    }
    // SAFETY: The pixel buffer is readable for as long as its lock is held.
    if unsafe { CVPixelBufferGetPixelFormatType(buffer) } != BGRA {
        return Err(FfError::invalid("the screen frame has an unexpected format"));
    }
    // SAFETY: Read-only locking does not change the frame.
    if unsafe { CVPixelBufferLockBaseAddress(buffer, 1) } != 0 {
        return Err(FfError::invalid("the screen frame could not be read"));
    }
    let guard = PixelBufferGuard { buffer };
    // SAFETY: The buffer is locked until `guard` drops.
    let base = unsafe { CVPixelBufferGetBaseAddress(buffer) };
    if base.is_null() {
        return Err(FfError::damaged("the screen frame could not be read"));
    }
    // SAFETY: Accessor calls read immutable metadata of the locked buffer.
    let width = unsafe { CVPixelBufferGetWidth(buffer) };
    let height = unsafe { CVPixelBufferGetHeight(buffer) };
    let stride = unsafe { CVPixelBufferGetBytesPerRow(buffer) };
    if width == 0 || height == 0 || width > 100_000 || height > 100_000 {
        return Err(FfError::invalid("the screen picture is out of range"));
    }
    let len = stride
        .checked_mul(height)
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    // SAFETY: The locked base address is valid for `stride * height` bytes as reported by CoreVideo.
    let data = unsafe { std::slice::from_raw_parts(base.cast::<u8>(), len) };
    let mut rgba = bgra_to_rgba(width as u32, height as u32, stride, data)?;
    drop(guard);
    unpremultiply_rgba(&mut rgba);
    Ok(RawImage {
        width: width as u32,
        height: height as u32,
        rgba,
    })
}

objc2::define_class!(
    // SAFETY: NSObject has no subclassing rules, and this class holds only the first-frame sender.
    #[unsafe(super(objc2::runtime::NSObject))]
    #[name = "QuireHutStillFrame"]
    #[ivars = Mutex<Option<mpsc::SyncSender<Result<RawImage>>>>]
    struct StillFrameOutput;

    impl StillFrameOutput {}

    unsafe impl NSObjectProtocol for StillFrameOutput {}

    unsafe impl SCStreamOutput for StillFrameOutput {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn did_output(
            &self,
            _stream: &SCStream,
            sample_buffer: &CMSampleBuffer,
            kind: SCStreamOutputType,
        ) {
            if kind != SCStreamOutputType::Screen {
                return;
            }
            let image = sample_buffer_to_rgba(sample_buffer);
            let sender = self.ivars().lock().ok().and_then(|mut slot| slot.take());
            if let Some(tx) = sender {
                let _ = tx.send(image);
            }
        }
    }
);

fn stream_frame(filter: &SCContentFilter, config: &SCStreamConfiguration) -> Result<RawImage> {
    let (frame_tx, frame_rx) = mpsc::sync_channel(1);
    let output = StillFrameOutput::alloc().set_ivars(Mutex::new(Some(frame_tx)));
    // SAFETY: `init` of NSObject, after the ivars were set.
    let output: Retained<StillFrameOutput> = unsafe { msg_send![super(output), init] };
    // SAFETY: The filter and configuration are live objects with valid content.
    let stream = unsafe { SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), filter, config, None) };
    let queue = DispatchQueue::new("quiry.capture.frame", None);
    let protocol: &ProtocolObject<dyn SCStreamOutput> = ProtocolObject::from_ref(&*output);
    let added = unsafe {
        stream.addStreamOutput_type_sampleHandlerQueue_error(protocol, SCStreamOutputType::Screen, Some(&queue))
    };
    added.map_err(|error| ns_error(&error))?;
    let (start_tx, start_rx) = mpsc::sync_channel(1);
    let started_block = RcBlock::new(move |error: *mut NSError| {
        let result = if error.is_null() {
            Ok(())
        } else {
            // SAFETY: ScreenCaptureKit passes a valid error for the duration of the callback.
            Err(ns_error(unsafe { &*error }))
        };
        let _ = start_tx.send(result);
    });
    // SAFETY: The completion block is kept alive until the call returns.
    unsafe {
        stream.startCaptureWithCompletionHandler(Some(&started_block));
    }
    let started = recv(start_rx, "the screen stream did not start")?;
    let result = match started {
        Ok(()) => recv(frame_rx, "the screen stream sent no frame")?,
        Err(error) => Err(error),
    };
    // SAFETY: The stream was started above; stopping releases its output.
    unsafe {
        stream.stopCaptureWithCompletionHandler(None);
    }
    result
}

fn capture_filter(
    filter: &SCContentFilter,
    source: &CaptureSource,
    ask: &StillAsk,
    is_window: bool,
) -> Result<RawImage> {
    let config = configuration(source.width, source.height, ask, is_window);
    match backend() {
        Backend::ScreenshotManager => screenshot_manager(filter, &config),
        Backend::Stream => stream_frame(filter, &config),
        Backend::Tool => Err(FfError::invalid("screencapture is not available")),
    }
}

fn apply_area(mut source: CaptureSource, image: RawImage, area: Option<&Area>) -> Result<Still> {
    let Some(area) = area else {
        source.width = image.width;
        source.height = image.height;
        source.check()?;
        return Ok(Still {
            source,
            width: image.width,
            height: image.height,
            rgba: image.rgba,
        });
    };
    let crop_x = area.x.round() as i64 - source.x as i64;
    let crop_y = area.y.round() as i64 - source.y as i64;
    let crop_w = area.w.round().max(1.0) as i64;
    let crop_h = area.h.round().max(1.0) as i64;
    let (width, height, rgba) = crop_rgba(image.width, image.height, &image.rgba, crop_x, crop_y, crop_w, crop_h)?;
    source.kind = CaptureSourceKind::Area;
    source.name = "Selected area".to_owned();
    source.width = width;
    source.height = height;
    source.x = source.x.saturating_add(crop_x as i32);
    source.y = source.y.saturating_add(crop_y as i32);
    source.check()?;
    Ok(Still {
        source,
        width,
        height,
        rgba,
    })
}

fn display_intersection(source: &CaptureSource, area: &Area) -> f64 {
    let x0 = (source.x as f64).max(area.x as f64);
    let y0 = (source.y as f64).max(area.y as f64);
    let x1 = (source.x as f64 + source.width as f64).min(area.x as f64 + area.w as f64);
    let y1 = (source.y as f64 + source.height as f64).min(area.y as f64 + area.h as f64);
    if x1 <= x0 || y1 <= y0 {
        0.0
    } else {
        (x1 - x0) * (y1 - y0)
    }
}

fn capture_display(
    entry: &(Retained<SCDisplay>, DisplayGeometry),
    index: usize,
    own: &[Retained<SCWindow>],
    ask: &StillAsk,
) -> Result<Still> {
    let source = display_source(index, entry.1)?;
    let filter = display_filter(&entry.0, own);
    let image = capture_filter(&filter, &source, ask, false)?;
    apply_area(source, image, ask.area.as_ref())
}

fn capture_window(window: &SCWindow, info: &WindowInfo, displays: &[DisplayGeometry], ask: &StillAsk) -> Result<Still> {
    let main = CGMainDisplayID();
    let source = window_source(info, displays, main)?;
    let filter = window_filter(window);
    let image = capture_filter(&filter, &source, ask, true)?;
    apply_area(source, image, ask.area.as_ref())
}

fn capture_still_sck(ask: &StillAsk) -> Result<Vec<Still>> {
    validate_area(ask.area.as_ref())?;
    if !application_authorized() {
        return Err(permission_needed());
    }
    let content = shareable_content()?;
    let own = own_windows(&content);
    let displays = ordered_displays(&content);
    let geometry: Vec<DisplayGeometry> = displays.iter().map(|(_, geom)| *geom).collect();
    let mut stills = Vec::new();
    if let Some(wanted) = ask.source.as_deref() {
        if let Some(rest) = wanted.strip_prefix("window-") {
            let id = rest
                .parse::<u32>()
                .ok()
                .filter(|id| *id > 0)
                .ok_or_else(|| FfError::invalid("that window is not available"))?;
            let own_pid = std::process::id() as i32;
            // SAFETY: `content` is live shareable content and its windows are live objects.
            let windows = unsafe { content.windows().to_vec() };
            let window = windows
                .into_iter()
                .find(|window| {
                    let info = window_info(window);
                    info.id == id
                        && window_is_offered(
                            own_pid,
                            info.owner_pid,
                            info.on_screen,
                            info.layer,
                            info.width,
                            info.height,
                        )
                })
                .ok_or_else(|| FfError::invalid("that window is not available"))?;
            let info = window_info(&window);
            stills.push(capture_window(&window, &info, &geometry, ask)?);
        } else if let Some(rest) = wanted.strip_prefix("display-") {
            let index = rest
                .parse::<usize>()
                .ok()
                .filter(|index| (1..=32).contains(index))
                .ok_or_else(|| FfError::invalid("that display is not available"))?;
            let entry = displays
                .get(index - 1)
                .ok_or_else(|| FfError::invalid("that display is not available"))?;
            stills.push(capture_display(entry, index, &own, ask)?);
        } else {
            return Err(FfError::invalid("that capture source is not available"));
        }
    } else if let Some(area) = ask.area.as_ref() {
        let mut best: Option<(usize, f64)> = None;
        for (position, (_, geom)) in displays.iter().enumerate() {
            let source = display_source(position + 1, *geom)?;
            let overlap = display_intersection(&source, area);
            if overlap > 0.0 && best.is_none_or(|(_, top)| overlap > top) {
                best = Some((position, overlap));
            }
        }
        let (position, _) = best.ok_or_else(|| FfError::invalid("the selected area is empty"))?;
        stills.push(capture_display(&displays[position], position + 1, &own, ask)?);
    } else {
        for (position, entry) in displays.iter().enumerate() {
            stills.push(capture_display(entry, position + 1, &own, ask)?);
        }
    }
    if stills.is_empty() {
        return Err(FfError::invalid("no screen is available"));
    }
    Ok(stills)
}

pub(crate) fn build_macos_screencapture_args(req: &NativeShotRequest, out_path: &std::path::Path) -> Vec<String> {
    let mut args = vec!["-x".to_owned(), "-t".to_owned(), "png".to_owned()];
    if req.include_pointer {
        args.push("-C".to_owned());
    }
    if !req.include_shadow {
        args.push("-o".to_owned());
    }
    if req.delay_seconds > 0 && req.delay_seconds <= 10 && req.mode == "display" {
        args.push("-T".to_owned());
        args.push(req.delay_seconds.to_string());
    }
    match req.mode.as_str() {
        "area" => {
            if let Some(ref r) = req.rect {
                args.push("-R".to_owned());
                args.push(format!("{},{},{},{}", r.x, r.y, r.w.max(1), r.h.max(1)));
            } else {
                args.push("-i".to_owned());
            }
        }
        "window" => {
            args.push("-i".to_owned());
            args.push("-W".to_owned());
        }
        "display" => {
            if let Some(d) = req.display {
                if d >= 1 {
                    args.push("-D".to_owned());
                    args.push(d.to_string());
                }
            }
        }
        _ => {
            args.push("-i".to_owned());
        }
    }
    args.push(out_path.to_string_lossy().into_owned());
    args
}

pub(crate) fn run_macos_screencapture(broker: &Broker, req: &NativeShotRequest) -> Result<serde_json::Value> {
    let staging = tempfile::Builder::new()
        .prefix("shot-")
        .tempdir_in(broker.capture_staging())?;
    let tmp_path = staging.path().join("screen.png");
    let args = build_macos_screencapture_args(req, &tmp_path);
    let status = std::process::Command::new("/usr/sbin/screencapture")
        .args(&args)
        .status()
        .map_err(|_| FfError::invalid("screencapture unavailable"))?;

    if !tmp_path.is_file() || std::fs::metadata(&tmp_path).map(|m| m.len()).unwrap_or(0) == 0 {
        if status.success() || status.code() == Some(1) {
            return Ok(serde_json::Value::Null);
        }
        return Err(FfError::invalid("screen capture failed"));
    }

    broker.import_capture(&tmp_path, "png", req.label.clone())
}

pub(crate) fn build_mac_still_args(ask: &StillAsk, out_path: &std::path::Path) -> Result<Vec<String>> {
    let mut args = vec!["-x".to_owned(), "-t".to_owned(), "png".to_owned()];
    if ask.pointer {
        args.push("-C".to_owned());
    }
    if !ask.shadow {
        args.push("-o".to_owned());
    }
    if let Some(area) = &ask.area {
        validate_area(Some(area))?;
        args.push("-R".to_owned());
        args.push(format!(
            "{},{},{},{}",
            area.x.round() as i64,
            area.y.round() as i64,
            area.w.round().max(1.0) as i64,
            area.h.round().max(1.0) as i64
        ));
    }
    if let Some(source) = &ask.source {
        let display = source
            .strip_prefix("display-")
            .and_then(|n| n.parse::<u32>().ok())
            .filter(|n| (1..=32).contains(n))
            .ok_or_else(|| FfError::invalid("that display is not available"))?;
        args.push("-D".to_owned());
        args.push(display.to_string());
    }
    args.push(out_path.to_string_lossy().into_owned());
    Ok(args)
}

fn capture_still_tool(ask: &StillAsk) -> Result<Vec<Still>> {
    let dir = tempfile::Builder::new().prefix("shot-").tempdir()?;
    let path = dir.path().join("screen.png");
    let args = build_mac_still_args(ask, &path)?;
    let status = std::process::Command::new("/usr/sbin/screencapture")
        .args(&args)
        .status()
        .map_err(|_| FfError::invalid("screencapture unavailable"))?;
    if !path.is_file() || std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) == 0 {
        if status.success() || status.code() == Some(1) {
            return Ok(Vec::new());
        }
        return Err(FfError::invalid("screen capture failed"));
    }
    let image = image::open(&path).map_err(|_| FfError::damaged("the screenshot could not be read"))?;
    let pixels = image.to_rgba8();
    let (width, height) = pixels.dimensions();
    if width == 0 || height == 0 || width > 100_000 || height > 100_000 {
        return Err(FfError::invalid("the screen picture is out of range"));
    }
    let rgba = pixels.into_raw();
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    if rgba.len() != expected {
        return Err(FfError::damaged("the screenshot could not be read"));
    }
    let source = CaptureSource {
        id: ask.source.clone().unwrap_or_else(|| "screen".into()),
        kind: if ask.area.is_some() {
            CaptureSourceKind::Area
        } else {
            CaptureSourceKind::Screen
        },
        name: "Screen".into(),
        width,
        height,
        scale: 1.0,
        x: 0,
        y: 0,
    };
    source.check()?;
    Ok(vec![Still {
        source,
        width,
        height,
        rgba,
    }])
}

pub(crate) fn capture_still(ask: &StillAsk) -> Result<Vec<Still>> {
    if backend() == Backend::Tool {
        return capture_still_tool(ask);
    }
    capture_still_sck(ask)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgra_pixels_become_rgba_rows_with_stride() {
        let data = [
            1u8, 2, 3, 4, 5, 6, 7, 8, 99, 99, 99, 99, 9, 10, 11, 12, 13, 14, 15, 16, 99, 99, 99, 99,
        ];
        let rgba = bgra_to_rgba(2, 2, 12, &data).unwrap();
        assert_eq!(rgba, vec![3, 2, 1, 4, 7, 6, 5, 8, 11, 10, 9, 12, 15, 14, 13, 16]);
        assert!(bgra_to_rgba(2, 2, 6, &data).is_err());
    }

    #[test]
    fn premultiplied_pixels_become_straight() {
        let mut rgba = vec![128, 64, 0, 128, 10, 20, 30, 255, 0, 0, 0, 0];
        unpremultiply_rgba(&mut rgba);
        assert_eq!(&rgba[0..4], &[255, 128, 0, 128]);
        assert_eq!(&rgba[4..8], &[10, 20, 30, 255]);
        assert_eq!(&rgba[8..12], &[0, 0, 0, 0]);
    }

    #[test]
    fn display_scale_uses_backing_pixels() {
        assert_eq!(display_scale(1728.0, 3456), 2.0);
        assert_eq!(display_scale(0.0, 3456), 1.0);
        assert_eq!(display_scale(10.0, 0), 1.0);
    }

    #[test]
    fn a_screen_left_of_the_main_one_keeps_its_negative_origin() {
        let left = DisplayGeometry {
            id: 2,
            x: -1920.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
            pixel_width: 1920,
            pixel_height: 1080,
        };
        let source = display_source(2, left).unwrap();
        assert_eq!(source.id, "display-2");
        assert_eq!(source.x, -1920);
        assert_eq!(source.y, 0);
        assert_eq!(source.width, 1920);
        assert_eq!(source.scale, 1.0);
    }

    #[test]
    fn own_windows_are_left_out_of_the_source_list() {
        assert!(!window_is_offered(4242, Some(4242), true, 0, 800.0, 600.0));
        assert!(window_is_offered(4242, Some(7), true, 0, 800.0, 600.0));
        assert!(!window_is_offered(4242, Some(7), false, 0, 800.0, 600.0));
        assert!(!window_is_offered(4242, Some(7), true, 3, 800.0, 600.0));
        assert!(!window_is_offered(4242, None, true, 0, 800.0, 600.0));
    }

    #[test]
    fn refused_screen_access_asks_with_a_reason() {
        let refused = ability_for(Backend::ScreenshotManager, false, true);
        assert_eq!(refused.state, CaptureState::Ask);
        assert_eq!(refused.reason, "permission");
        let ready = ability_for(Backend::ScreenshotManager, true, true);
        assert_eq!(ready.state, CaptureState::Yes);
        let missing = ability_for(Backend::Tool, true, false);
        assert_eq!(missing.state, CaptureState::No);
    }

    #[test]
    fn macos_versions_choose_the_screenshot_backend() {
        assert_eq!(backend_for(14, 0, 0), Backend::ScreenshotManager);
        assert_eq!(backend_for(15, 4, 0), Backend::ScreenshotManager);
        assert_eq!(backend_for(13, 6, 0), Backend::Stream);
        assert_eq!(backend_for(12, 3, 0), Backend::Stream);
        assert_eq!(backend_for(12, 2, 0), Backend::Tool);
    }

    #[test]
    fn macos_screencapture_args_match_selected_mode_and_options() {
        let out = std::path::Path::new("/tmp/test.png");
        let area = NativeShotRequest {
            mode: "area".into(),
            display: None,
            rect: Some(crate::capture::ShotRect {
                x: -100,
                y: 20,
                w: 400,
                h: 300,
            }),
            include_pointer: true,
            include_shadow: false,
            hide_window: true,
            delay_seconds: 0,
            label: None,
        };
        let args = build_macos_screencapture_args(&area, out);
        assert!(args.contains(&"-C".to_owned()));
        assert!(args.contains(&"-o".to_owned()));
        assert!(args.contains(&"-R".to_owned()));
        assert!(args.contains(&"-100,20,400,300".to_owned()));

        let win = NativeShotRequest {
            mode: "window".into(),
            display: None,
            rect: None,
            include_pointer: false,
            include_shadow: true,
            hide_window: true,
            delay_seconds: 0,
            label: None,
        };
        let wargs = build_macos_screencapture_args(&win, out);
        assert!(wargs.contains(&"-i".to_owned()) && wargs.contains(&"-W".to_owned()));
        assert!(!wargs.contains(&"-C".to_owned()) && !wargs.contains(&"-o".to_owned()));
    }
}
