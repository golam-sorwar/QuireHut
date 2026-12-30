//! Linux stills. Wayland uses the desktop screenshot portal and X11 reads the root or a window directly.
//! Wayland offers no list of windows, so that list is refused with a reason instead of guessed.
use crate::capture::engine::{self, Still};
use ff_core::capture::{CaptureAbility, CaptureSource, CaptureSourceKind, CaptureState, StillAsk};
use ff_core::{Area, FfError, Result};
use std::path::{Path, PathBuf};

const MAX_DIMENSION: u32 = 100_000;
const MAX_PORTAL_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Desktop {
    X11,
    Wayland,
    None,
}

pub(crate) fn desktop_from(wayland: Option<&str>, display: Option<&str>, session: Option<&str>) -> Desktop {
    let present = |value: Option<&str>| value.is_some_and(|text| !text.trim().is_empty());
    let wayland_session = session.is_some_and(|text| text.trim().eq_ignore_ascii_case("wayland"));
    if present(wayland) || wayland_session {
        Desktop::Wayland
    } else if present(display) {
        Desktop::X11
    } else {
        Desktop::None
    }
}

pub(crate) fn current_desktop() -> Desktop {
    desktop_from(
        std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
        std::env::var("DISPLAY").ok().as_deref(),
        std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
    )
}

fn session_bus_visible() -> bool {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some_and(|value| !value.is_empty()) {
        return true;
    }
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|value| !value.is_empty())
        .is_some_and(|dir| Path::new(&dir).join("bus").exists())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShotAbilities {
    pub screens: CaptureAbility,
    pub windows: CaptureAbility,
    pub area: CaptureAbility,
    pub hide_own_windows: CaptureAbility,
}

pub(crate) fn abilities_for(desktop: Desktop, portal: bool, x11: bool) -> ShotAbilities {
    match desktop {
        Desktop::Wayland => {
            let shots = if portal {
                engine::ability(CaptureState::Ask, "portal")
            } else {
                engine::ability(CaptureState::No, "no-portal")
            };
            ShotAbilities {
                screens: shots.clone(),
                windows: engine::ability(CaptureState::No, "wayland-no-windows"),
                area: shots,
                hide_own_windows: engine::ability(CaptureState::No, "wayland-no-exclusion"),
            }
        }
        Desktop::X11 => {
            let shots = if x11 {
                engine::ability(CaptureState::Yes, "ready")
            } else {
                engine::ability(CaptureState::No, "x11-unavailable")
            };
            ShotAbilities {
                screens: shots.clone(),
                windows: shots.clone(),
                area: shots,
                hide_own_windows: engine::ability(CaptureState::No, "x11-no-exclusion"),
            }
        }
        Desktop::None => {
            let none = || engine::ability(CaptureState::No, "no-display");
            ShotAbilities {
                screens: none(),
                windows: none(),
                area: none(),
                hide_own_windows: none(),
            }
        }
    }
}

pub(crate) fn abilities() -> ShotAbilities {
    abilities_for(current_desktop(), session_bus_visible(), x11_available())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ByteOrder {
    Lsb,
    Msb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PixelFormat {
    pub bits_per_pixel: u8,
    pub scanline_pad: u8,
    pub byte_order: ByteOrder,
    pub red_mask: u32,
    pub green_mask: u32,
    pub blue_mask: u32,
}

#[derive(Debug, Clone, Copy)]
struct Component {
    mask: u32,
    shift: u32,
    max: u64,
}

impl Component {
    fn from_mask(mask: u32) -> Result<Self> {
        if mask == 0 {
            return Err(FfError::invalid("the screen picture has an unsupported pixel format"));
        }
        let width = mask.count_ones();
        let shift = mask.trailing_zeros();
        let shape = (1u64 << width) - 1;
        if (u64::from(mask) >> shift) != shape {
            return Err(FfError::invalid("the screen picture has an unsupported pixel format"));
        }
        Ok(Self {
            mask,
            shift,
            max: shape,
        })
    }

    fn scale(self, pixel: u32) -> u8 {
        let value = u64::from((pixel & self.mask) >> self.shift);
        ((value * 255 + self.max / 2) / self.max) as u8
    }
}

fn decode_pixel(bytes: &[u8], order: ByteOrder) -> u32 {
    match order {
        ByteOrder::Lsb => bytes
            .iter()
            .enumerate()
            .fold(0u32, |value, (index, byte)| value | u32::from(*byte) << (8 * index)),
        ByteOrder::Msb => bytes.iter().fold(0u32, |value, byte| (value << 8) | u32::from(*byte)),
    }
}

fn row_stride(width: u32, bits_per_pixel: u8, scanline_pad: u8) -> Result<usize> {
    if bits_per_pixel == 0 || bits_per_pixel % 8 != 0 || bits_per_pixel > 32 {
        return Err(FfError::invalid("the screen picture has an unsupported pixel format"));
    }
    if !matches!(scanline_pad, 8 | 16 | 32) {
        return Err(FfError::invalid("the screen picture has an unsupported pixel format"));
    }
    let bits = (width as usize)
        .checked_mul(bits_per_pixel as usize)
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    let pad = scanline_pad as usize;
    let padded = bits
        .checked_add(pad - 1)
        .map(|value| value / pad * pad)
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    Ok(padded / 8)
}

pub(crate) fn x11_to_rgba(width: u32, height: u32, format: PixelFormat, data: &[u8]) -> Result<Vec<u8>> {
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(FfError::invalid("the screen picture is out of range"));
    }
    if format.red_mask & format.green_mask != 0
        || format.green_mask & format.blue_mask != 0
        || format.red_mask & format.blue_mask != 0
    {
        return Err(FfError::invalid("the screen picture has an unsupported pixel format"));
    }
    let red = Component::from_mask(format.red_mask)?;
    let green = Component::from_mask(format.green_mask)?;
    let blue = Component::from_mask(format.blue_mask)?;
    let stride = row_stride(width, format.bits_per_pixel, format.scanline_pad)?;
    let needed = stride
        .checked_mul(height as usize)
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    if data.len() < needed {
        return Err(FfError::damaged("the screenshot could not be read"));
    }
    let bytes_per_pixel = format.bits_per_pixel as usize / 8;
    let total = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    let mut out = Vec::with_capacity(total);
    for y in 0..height as usize {
        let row = y * stride;
        for x in 0..width as usize {
            let start = row + x * bytes_per_pixel;
            let pixel = decode_pixel(&data[start..start + bytes_per_pixel], format.byte_order);
            out.push(red.scale(pixel));
            out.push(green.scale(pixel));
            out.push(blue.scale(pixel));
            out.push(255);
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RawImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub(crate) fn rgba_from_png(bytes: &[u8]) -> Result<RawImage> {
    if bytes.is_empty() || bytes.len() as u64 > MAX_PORTAL_BYTES {
        return Err(FfError::invalid("the screenshot could not be read"));
    }
    let image = image::load_from_memory(bytes).map_err(|_| FfError::damaged("the screenshot could not be read"))?;
    let (width, height) = (image.width(), image.height());
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(FfError::invalid("the screen picture is out of range"));
    }
    let rgba = image.to_rgba8().into_raw();
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    if rgba.len() != expected {
        return Err(FfError::damaged("the screenshot could not be read"));
    }
    Ok(RawImage { width, height, rgba })
}

#[cfg(unix)]
fn path_from_bytes(bytes: Vec<u8>) -> Result<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    Ok(std::ffi::OsString::from_vec(bytes).into())
}

#[cfg(not(unix))]
fn path_from_bytes(bytes: Vec<u8>) -> Result<PathBuf> {
    String::from_utf8(bytes)
        .map(PathBuf::from)
        .map_err(|_| FfError::invalid("the portal returned an unexpected picture location"))
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(text: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    let mut index = 0;
    while index < text.len() {
        if text[index] == b'%' {
            if index + 2 >= text.len() {
                return Err(FfError::invalid("the portal returned an unexpected picture location"));
            }
            let high = hex_digit(text[index + 1])
                .ok_or_else(|| FfError::invalid("the portal returned an unexpected picture location"))?;
            let low = hex_digit(text[index + 2])
                .ok_or_else(|| FfError::invalid("the portal returned an unexpected picture location"))?;
            out.push((high << 4) | low);
            index += 3;
        } else {
            out.push(text[index]);
            index += 1;
        }
    }
    Ok(out)
}

pub(crate) fn file_uri_path(uri: &str) -> Result<PathBuf> {
    let bad = || FfError::invalid("the portal returned an unexpected picture location");
    if uri.len() > 4096 {
        return Err(bad());
    }
    let rest = uri.strip_prefix("file://").ok_or_else(bad)?;
    let slash = rest.find('/').ok_or_else(bad)?;
    let host = &rest[..slash];
    if !host.is_empty() && host != "localhost" {
        return Err(bad());
    }
    let bytes = percent_decode(&rest.as_bytes()[slash..])?;
    if bytes.is_empty() || bytes.len() > 4096 || bytes.contains(&0) {
        return Err(bad());
    }
    path_from_bytes(bytes)
}

#[cfg(target_os = "linux")]
fn read_portal_image(path: &Path) -> Result<RawImage> {
    let metadata = std::fs::metadata(path).map_err(|_| FfError::invalid("the screenshot could not be read"))?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_PORTAL_BYTES {
        return Err(FfError::invalid("the screenshot could not be read"));
    }
    let bytes = std::fs::read(path).map_err(|_| FfError::invalid("the screenshot could not be read"))?;
    rgba_from_png(&bytes)
}

#[cfg(target_os = "linux")]
pub(crate) fn portal_still(interactive: bool) -> Result<RawImage> {
    use ashpd::desktop::screenshot::Screenshot;
    use ashpd::desktop::ResponseError;

    let uri = ashpd::zbus::block_on(async {
        let request = Screenshot::request()
            .interactive(interactive)
            .modal(true)
            .send()
            .await
            .map_err(portal_error)?;
        let response = request.response().map_err(portal_error)?;
        Ok::<String, FfError>(response.uri().as_str().to_owned())
    })?;
    fn portal_error(error: ashpd::Error) -> FfError {
        match error {
            ashpd::Error::Response(ResponseError::Cancelled) => FfError::Cancelled,
            ashpd::Error::PortalNotFound(_) => FfError::invalid("the desktop portal is not available"),
            _ => FfError::invalid("screen capture through the desktop portal failed"),
        }
    }
    let path = file_uri_path(&uri)?;
    read_portal_image(&path)
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn portal_still(_interactive: bool) -> Result<RawImage> {
    Err(FfError::invalid("the desktop portal is not available on this system"))
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ScreenEntry {
    pub root: u32,
    pub width: u32,
    pub height: u32,
    pub visual: u32,
}

pub(crate) fn validate_area(area: Option<&Area>) -> Result<()> {
    let Some(area) = area else {
        return Ok(());
    };
    let fits = [area.x, area.y, area.w, area.h].iter().all(|v| v.is_finite())
        && area.w > 0.0
        && area.h > 0.0
        && area.w <= MAX_DIMENSION as f32
        && area.h <= MAX_DIMENSION as f32
        && area.x.abs() <= 1_000_000.0
        && area.y.abs() <= 1_000_000.0;
    if fits {
        Ok(())
    } else {
        Err(FfError::invalid("the selected area is out of range"))
    }
}

pub(crate) fn crop_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
    x: i64,
    y: i64,
    w: i64,
    h: i64,
) -> Result<(u32, u32, Vec<u8>)> {
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(width as i64);
    let y1 = (y + h).min(height as i64);
    if x1 <= x0 || y1 <= y0 {
        return Err(FfError::invalid("the selected area is empty"));
    }
    let cw = (x1 - x0) as usize;
    let ch = (y1 - y0) as usize;
    let stride = width as usize * 4;
    let needed = stride
        .checked_mul(height as usize)
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    if rgba.len() < needed {
        return Err(FfError::damaged("the screenshot could not be read"));
    }
    let mut out = Vec::with_capacity(cw * ch * 4);
    for row in y0 as usize..y1 as usize {
        let start = (row * width as usize + x0 as usize) * 4;
        out.extend_from_slice(&rgba[start..start + cw * 4]);
    }
    Ok((cw as u32, ch as u32, out))
}

pub(crate) fn apply_area(mut source: CaptureSource, image: RawImage, area: Option<&Area>) -> Result<Still> {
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

pub(crate) fn display_intersection(source: &CaptureSource, area: &Area) -> f64 {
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

pub(crate) fn window_is_offered(
    own_pid: u32,
    owner_pid: u32,
    viewable: bool,
    override_redirect: bool,
    width: i64,
    height: i64,
) -> bool {
    viewable
        && !override_redirect
        && owner_pid != own_pid
        && (1..=MAX_DIMENSION as i64).contains(&width)
        && (1..=MAX_DIMENSION as i64).contains(&height)
}

pub(crate) fn window_source(
    id: u64,
    title: &str,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    scale: f32,
) -> Result<CaptureSource> {
    let name = if title.trim().is_empty() {
        "Window".to_owned()
    } else {
        title.trim().chars().take(300).collect()
    };
    let scale = if scale.is_finite() && (0.1..=20.0).contains(&scale) {
        scale
    } else {
        1.0
    };
    let source = CaptureSource {
        id: format!("window-{id}"),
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

pub(crate) fn display_source(index: usize, width: u32, height: u32) -> Result<CaptureSource> {
    let source = CaptureSource {
        id: format!("display-{index}"),
        kind: CaptureSourceKind::Screen,
        name: format!("Display {index}"),
        width,
        height,
        scale: 1.0,
        x: 0,
        y: 0,
    };
    source.check()?;
    Ok(source)
}

/// The pointer of XFixes at its place in root coordinates.
pub(crate) struct Cursor<'a> {
    pub x: i64,
    pub y: i64,
    pub width: u32,
    pub height: u32,
    pub xhot: u32,
    pub yhot: u32,
    pub pixels: &'a [u32],
}

/// Draws an XFixes cursor image over an image whose top-left is at `origin` in root coordinates.
pub(crate) fn blend_pointer(
    (width, height): (u32, u32),
    rgba: &mut [u8],
    (origin_x, origin_y): (i64, i64),
    cursor: &Cursor,
) -> Result<()> {
    let &Cursor {
        x: pointer_x,
        y: pointer_y,
        width: cursor_width,
        height: cursor_height,
        xhot,
        yhot,
        pixels,
    } = cursor;
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(FfError::invalid("the screen picture is out of range"));
    }
    let needed = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    if rgba.len() != needed {
        return Err(FfError::damaged("the screenshot could not be read"));
    }
    if cursor_width == 0
        || cursor_height == 0
        || cursor_width > 1024
        || cursor_height > 1024
        || pixels.len() != cursor_width as usize * cursor_height as usize
    {
        return Err(FfError::invalid("the pointer picture is out of range"));
    }
    let left = pointer_x - i64::from(xhot);
    let top = pointer_y - i64::from(yhot);
    for cy in 0..cursor_height as i64 {
        let dy = top + cy - origin_y;
        if dy < 0 || dy >= height as i64 {
            continue;
        }
        for cx in 0..cursor_width as i64 {
            let dx = left + cx - origin_x;
            if dx < 0 || dx >= width as i64 {
                continue;
            }
            let pixel = pixels[(cy as usize) * (cursor_width as usize) + cx as usize];
            let alpha = (pixel >> 24) & 0xff;
            if alpha == 0 {
                continue;
            }
            let inverse = 255 - alpha;
            let offset = ((dy as usize) * (width as usize) + dx as usize) * 4;
            let blend = |source: u32, destination: u8| -> u8 {
                let mixed = source + (u32::from(destination) * inverse + 127) / 255;
                mixed.min(255) as u8
            };
            let red = (pixel >> 16) & 0xff;
            let green = (pixel >> 8) & 0xff;
            let blue = pixel & 0xff;
            rgba[offset] = blend(red, rgba[offset]);
            rgba[offset + 1] = blend(green, rgba[offset + 1]);
            rgba[offset + 2] = blend(blue, rgba[offset + 2]);
            rgba[offset + 3] = 255;
        }
    }
    Ok(())
}

pub(crate) fn sources() -> Result<Vec<CaptureSource>> {
    match current_desktop() {
        Desktop::Wayland => Err(FfError::invalid("the window list is not available on Wayland")),
        Desktop::X11 => x11_sources(),
        Desktop::None => Err(FfError::invalid("no display is available")),
    }
}

pub(crate) fn capture_still(ask: &StillAsk) -> Result<Vec<Still>> {
    validate_area(ask.area.as_ref())?;
    match current_desktop() {
        Desktop::Wayland => capture_wayland(ask),
        Desktop::X11 => x11_capture_still(ask),
        Desktop::None => Err(FfError::invalid("no display is available")),
    }
}

fn capture_wayland(ask: &StillAsk) -> Result<Vec<Still>> {
    if ask.source.is_some() {
        return Err(FfError::invalid("that capture source is not available on Wayland"));
    }
    if ask.pointer {
        return Err(FfError::invalid("pointer capture is not available on Wayland"));
    }
    let area = ask.area.is_some();
    let image = portal_still(area)?;
    let source = if area {
        CaptureSource {
            id: "area".into(),
            kind: CaptureSourceKind::Area,
            name: "Selected area".into(),
            width: image.width,
            height: image.height,
            scale: 1.0,
            x: 0,
            y: 0,
        }
    } else {
        CaptureSource {
            id: "screen".into(),
            kind: CaptureSourceKind::Screen,
            name: "Screen".into(),
            width: image.width,
            height: image.height,
            scale: 1.0,
            x: 0,
            y: 0,
        }
    };
    source.check()?;
    Ok(vec![Still {
        source,
        width: image.width,
        height: image.height,
        rgba: image.rgba,
    }])
}

#[cfg(target_os = "linux")]
fn x11_available() -> bool {
    x11rb::connect(None).is_ok()
}

#[cfg(not(target_os = "linux"))]
fn x11_available() -> bool {
    false
}

#[cfg(target_os = "linux")]
fn x11_sources() -> Result<Vec<CaptureSource>> {
    platform::sources()
}

#[cfg(not(target_os = "linux"))]
fn x11_sources() -> Result<Vec<CaptureSource>> {
    Err(FfError::invalid("X11 capture is not available on this system"))
}

#[cfg(target_os = "linux")]
fn x11_capture_still(ask: &StillAsk) -> Result<Vec<Still>> {
    platform::capture_still(ask)
}

#[cfg(not(target_os = "linux"))]
fn x11_capture_still(_ask: &StillAsk) -> Result<Vec<Still>> {
    Err(FfError::invalid("X11 capture is not available on this system"))
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use ff_core::capture::CaptureSource;
    use std::collections::HashSet;
    use x11rb::connection::Connection;
    use x11rb::protocol::xfixes;
    use x11rb::protocol::xproto::{self, AtomEnum, ImageFormat, ImageOrder, MapState, Window};
    use x11rb::rust_connection::RustConnection;

    struct Atoms {
        net_wm_name: u32,
        utf8_string: u32,
        net_wm_pid: u32,
        net_client_list: u32,
    }

    #[derive(Debug, Clone)]
    struct RawWindow {
        id: Window,
        root: Window,
        title: String,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        visual: u32,
    }

    fn failed<E>(_: E, what: &'static str) -> FfError {
        FfError::invalid(what)
    }

    fn intern(conn: &RustConnection, name: &[u8]) -> Result<u32> {
        let cookie = xproto::intern_atom(conn, false, name).map_err(|e| failed(e, "the X server is not available"))?;
        let reply = cookie.reply().map_err(|e| failed(e, "the X server is not available"))?;
        Ok(reply.atom)
    }

    fn atoms(conn: &RustConnection) -> Result<Atoms> {
        Ok(Atoms {
            net_wm_name: intern(conn, b"_NET_WM_NAME")?,
            utf8_string: intern(conn, b"UTF8_STRING")?,
            net_wm_pid: intern(conn, b"_NET_WM_PID")?,
            net_client_list: intern(conn, b"_NET_CLIENT_LIST")?,
        })
    }

    fn byte_order(conn: &RustConnection) -> ByteOrder {
        if conn.setup().image_byte_order == ImageOrder::MSB_FIRST {
            ByteOrder::Msb
        } else {
            ByteOrder::Lsb
        }
    }

    fn read_u32(bytes: &[u8], order: ByteOrder) -> Option<u32> {
        if bytes.len() < 4 {
            return None;
        }
        let chunk = [bytes[0], bytes[1], bytes[2], bytes[3]];
        Some(match order {
            ByteOrder::Lsb => u32::from_le_bytes(chunk),
            ByteOrder::Msb => u32::from_be_bytes(chunk),
        })
    }

    fn screens(conn: &RustConnection) -> Vec<ScreenEntry> {
        conn.setup()
            .roots
            .iter()
            .map(|screen| ScreenEntry {
                root: screen.root,
                width: u32::from(screen.width_in_pixels),
                height: u32::from(screen.height_in_pixels),
                visual: screen.root_visual,
            })
            .collect()
    }

    fn collect_children(
        conn: &RustConnection,
        window: Window,
        depth: u8,
        out: &mut Vec<Window>,
        seen: &mut HashSet<Window>,
    ) {
        if depth > 3 || out.len() >= 1000 {
            return;
        }
        let Ok(cookie) = xproto::query_tree(conn, window) else {
            return;
        };
        let Ok(tree) = cookie.reply() else {
            return;
        };
        for child in tree.children {
            if out.len() >= 1000 {
                break;
            }
            if seen.insert(child) {
                out.push(child);
            }
            collect_children(conn, child, depth + 1, out, seen);
        }
    }

    fn top_level_windows(conn: &RustConnection, root: Window, atoms: &Atoms, order: ByteOrder) -> Vec<Window> {
        let mut ids = Vec::new();
        if let Ok(cookie) = xproto::get_property(conn, false, root, atoms.net_client_list, AtomEnum::WINDOW, 0, 2048) {
            if let Ok(reply) = cookie.reply() {
                if reply.format == 32 {
                    for chunk in reply.value.chunks_exact(4) {
                        if let Some(id) = read_u32(chunk, order) {
                            if id != 0 {
                                ids.push(id);
                            }
                        }
                    }
                }
            }
        }
        if ids.is_empty() {
            let mut seen = HashSet::new();
            collect_children(conn, root, 0, &mut ids, &mut seen);
        }
        ids
    }

    fn clean_title(raw: &str) -> Option<String> {
        let cleaned: String = raw.chars().filter(|c| !c.is_control()).collect();
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.chars().take(300).collect())
        }
    }

    fn window_title(conn: &RustConnection, window: Window, atoms: &Atoms) -> Option<String> {
        if let Ok(cookie) = xproto::get_property(conn, false, window, atoms.net_wm_name, atoms.utf8_string, 0, 256) {
            if let Ok(reply) = cookie.reply() {
                if reply.format == 8 && !reply.value.is_empty() {
                    let text = String::from_utf8_lossy(&reply.value);
                    if let Some(title) = clean_title(&text) {
                        return Some(title);
                    }
                }
            }
        }
        if let Ok(cookie) = xproto::get_property(conn, false, window, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 256) {
            if let Ok(reply) = cookie.reply() {
                if reply.format == 8 && !reply.value.is_empty() {
                    let text = match std::str::from_utf8(&reply.value) {
                        Ok(value) => value.to_owned(),
                        Err(_) => reply.value.iter().map(|byte| char::from(*byte)).collect(),
                    };
                    if let Some(title) = clean_title(&text) {
                        return Some(title);
                    }
                }
            }
        }
        None
    }

    fn window_pid(conn: &RustConnection, window: Window, atoms: &Atoms, order: ByteOrder) -> u32 {
        let Ok(cookie) = xproto::get_property(conn, false, window, atoms.net_wm_pid, AtomEnum::CARDINAL, 0, 1) else {
            return 0;
        };
        let Ok(reply) = cookie.reply() else {
            return 0;
        };
        if reply.format == 32 {
            read_u32(&reply.value, order).unwrap_or(0)
        } else {
            0
        }
    }

    fn window_info(
        conn: &RustConnection,
        window: Window,
        atoms: &Atoms,
        own_pid: u32,
        order: ByteOrder,
    ) -> Option<RawWindow> {
        let attributes = xproto::get_window_attributes(conn, window).ok()?.reply().ok()?;
        let geometry = xproto::get_geometry(conn, window).ok()?.reply().ok()?;
        let pid = window_pid(conn, window, atoms, order);
        if !window_is_offered(
            own_pid,
            pid,
            attributes.map_state == MapState::VIEWABLE,
            attributes.override_redirect,
            i64::from(geometry.width),
            i64::from(geometry.height),
        ) {
            return None;
        }
        let title = window_title(conn, window, atoms)?;
        let translated = xproto::translate_coordinates(conn, window, geometry.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        if !translated.same_screen {
            return None;
        }
        Some(RawWindow {
            id: window,
            root: geometry.root,
            title,
            x: i32::from(translated.dst_x),
            y: i32::from(translated.dst_y),
            width: u32::from(geometry.width),
            height: u32::from(geometry.height),
            visual: attributes.visual,
        })
    }

    fn windows(conn: &RustConnection, atoms: &Atoms, order: ByteOrder) -> Vec<RawWindow> {
        let own_pid = std::process::id();
        let mut list = Vec::new();
        let mut seen = HashSet::new();
        for screen in &conn.setup().roots {
            for id in top_level_windows(conn, screen.root, atoms, order) {
                if !seen.insert(id) {
                    continue;
                }
                if let Some(info) = window_info(conn, id, atoms, own_pid, order) {
                    list.push(info);
                }
            }
        }
        list.sort_by(|a, b| {
            a.title
                .to_lowercase()
                .cmp(&b.title.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    pub(super) fn sources() -> Result<Vec<CaptureSource>> {
        let (conn, _) = x11rb::connect(None).map_err(|e| failed(e, "the X server is not available"))?;
        let entries = screens(&conn);
        if entries.is_empty() {
            return Err(FfError::invalid("no screen is available"));
        }
        let atoms = atoms(&conn)?;
        let order = byte_order(&conn);
        let mut list = Vec::new();
        for (position, entry) in entries.iter().enumerate() {
            if let Ok(source) = display_source(position + 1, entry.width, entry.height) {
                list.push(source);
            }
        }
        for entry in windows(&conn, &atoms, order) {
            if let Ok(source) = window_source(
                u64::from(entry.id),
                &entry.title,
                entry.x,
                entry.y,
                entry.width,
                entry.height,
                1.0,
            ) {
                list.push(source);
            }
        }
        Ok(list)
    }

    fn capture_drawable(
        conn: &RustConnection,
        drawable: u32,
        width: u32,
        height: u32,
        visual_id: u32,
    ) -> Result<RawImage> {
        if width == 0 || height == 0 || width > u16::MAX as u32 || height > u16::MAX as u32 {
            return Err(FfError::invalid("the screen picture is out of range"));
        }
        let cookie = xproto::get_image(
            conn,
            ImageFormat::Z_PIXMAP,
            drawable,
            0,
            0,
            width as u16,
            height as u16,
            !0,
        )
        .map_err(|e| failed(e, "the screen is unavailable"))?;
        let reply = cookie
            .reply()
            .map_err(|e| failed(e, "the screen picture could not be read"))?;
        let setup = conn.setup();
        let format = setup
            .pixmap_formats
            .iter()
            .find(|format| format.depth == reply.depth)
            .ok_or_else(|| FfError::invalid("the screen picture has an unexpected format"))?;
        let visual = setup
            .roots
            .iter()
            .flat_map(|screen| screen.allowed_depths.iter())
            .flat_map(|depth| depth.visuals.iter())
            .find(|visual| visual.visual_id == visual_id)
            .ok_or_else(|| FfError::invalid("the screen picture has an unexpected format"))?;
        let pixel_format = PixelFormat {
            bits_per_pixel: format.bits_per_pixel,
            scanline_pad: format.scanline_pad,
            byte_order: if setup.image_byte_order == ImageOrder::MSB_FIRST {
                ByteOrder::Msb
            } else {
                ByteOrder::Lsb
            },
            red_mask: visual.red_mask,
            green_mask: visual.green_mask,
            blue_mask: visual.blue_mask,
        };
        let rgba = x11_to_rgba(width, height, pixel_format, &reply.data)?;
        Ok(RawImage { width, height, rgba })
    }

    fn draw_pointer(
        conn: &RustConnection,
        root: Window,
        image: &mut RawImage,
        origin_x: i64,
        origin_y: i64,
    ) -> Result<()> {
        let pointer = xproto::query_pointer(conn, root)
            .map_err(|e| failed(e, "the pointer is not available"))?
            .reply()
            .map_err(|e| failed(e, "the pointer is not available"))?;
        if !pointer.same_screen {
            return Ok(());
        }
        let cursor = xfixes::get_cursor_image(conn)
            .map_err(|e| failed(e, "the pointer is not available"))?
            .reply()
            .map_err(|e| failed(e, "the pointer is not available"))?;
        blend_pointer(
            (image.width, image.height),
            &mut image.rgba,
            (origin_x, origin_y),
            &Cursor {
                x: i64::from(pointer.root_x),
                y: i64::from(pointer.root_y),
                width: u32::from(cursor.width),
                height: u32::from(cursor.height),
                xhot: u32::from(cursor.xhot),
                yhot: u32::from(cursor.yhot),
                pixels: &cursor.cursor_image,
            },
        )
    }

    fn capture_screen(conn: &RustConnection, entry: &ScreenEntry, index: usize, ask: &StillAsk) -> Result<Still> {
        let source = display_source(index, entry.width, entry.height)?;
        let mut image = capture_drawable(conn, entry.root, entry.width, entry.height, entry.visual)?;
        if ask.pointer {
            draw_pointer(conn, entry.root, &mut image, 0, 0)?;
        }
        apply_area(source, image, ask.area.as_ref())
    }

    fn capture_window(conn: &RustConnection, entry: &RawWindow, ask: &StillAsk) -> Result<Still> {
        let source = window_source(
            u64::from(entry.id),
            &entry.title,
            entry.x,
            entry.y,
            entry.width,
            entry.height,
            1.0,
        )?;
        let mut image = capture_drawable(conn, entry.id, entry.width, entry.height, entry.visual)?;
        if ask.pointer {
            draw_pointer(conn, entry.root, &mut image, i64::from(entry.x), i64::from(entry.y))?;
        }
        apply_area(source, image, ask.area.as_ref())
    }

    pub(super) fn capture_still(ask: &StillAsk) -> Result<Vec<Still>> {
        validate_area(ask.area.as_ref())?;
        let (conn, _) = x11rb::connect(None).map_err(|e| failed(e, "the X server is not available"))?;
        let entries = screens(&conn);
        if entries.is_empty() {
            return Err(FfError::invalid("no screen is available"));
        }
        let atoms = atoms(&conn)?;
        let order = byte_order(&conn);
        let mut stills = Vec::new();
        if let Some(wanted) = ask.source.as_deref() {
            if let Some(rest) = wanted.strip_prefix("window-") {
                let id = rest
                    .parse::<u64>()
                    .ok()
                    .filter(|id| *id > 0)
                    .and_then(|id| u32::try_from(id).ok())
                    .ok_or_else(|| FfError::invalid("that window is not available"))?;
                let entry = windows(&conn, &atoms, order)
                    .into_iter()
                    .find(|entry| entry.id == id)
                    .ok_or_else(|| FfError::invalid("that window is not available"))?;
                stills.push(capture_window(&conn, &entry, ask)?);
            } else if let Some(rest) = wanted.strip_prefix("display-") {
                let index = rest
                    .parse::<usize>()
                    .ok()
                    .filter(|index| (1..=32).contains(index))
                    .ok_or_else(|| FfError::invalid("that display is not available"))?;
                let entry = entries
                    .get(index - 1)
                    .ok_or_else(|| FfError::invalid("that display is not available"))?;
                stills.push(capture_screen(&conn, entry, index, ask)?);
            } else {
                return Err(FfError::invalid("that capture source is not available"));
            }
        } else if let Some(area) = ask.area.as_ref() {
            let mut best: Option<(usize, f64)> = None;
            for (position, entry) in entries.iter().enumerate() {
                let source = display_source(position + 1, entry.width, entry.height)?;
                let overlap = display_intersection(&source, area);
                if overlap > 0.0 && best.is_none_or(|(_, top)| overlap > top) {
                    best = Some((position, overlap));
                }
            }
            let (position, _) = best.ok_or_else(|| FfError::invalid("the selected area is empty"))?;
            stills.push(capture_screen(&conn, &entries[position], position + 1, ask)?);
        } else {
            for (position, entry) in entries.iter().enumerate() {
                stills.push(capture_screen(&conn, entry, position + 1, ask)?);
            }
        }
        if stills.is_empty() {
            return Err(FfError::invalid("no screen is available"));
        }
        Ok(stills)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_choice_prefers_wayland_and_needs_a_display() {
        assert_eq!(
            desktop_from(Some("wayland-0"), Some(":0"), Some("wayland")),
            Desktop::Wayland
        );
        assert_eq!(desktop_from(None, Some(":0"), Some("wayland")), Desktop::Wayland);
        assert_eq!(desktop_from(Some("wayland-1"), None, None), Desktop::Wayland);
        assert_eq!(desktop_from(None, Some(":0"), Some("x11")), Desktop::X11);
        assert_eq!(desktop_from(Some(""), Some(":0"), None), Desktop::X11);
        assert_eq!(desktop_from(None, Some(""), Some("x11")), Desktop::None);
        assert_eq!(desktop_from(None, None, None), Desktop::None);
    }

    #[test]
    fn wayland_has_no_windows_and_x11_needs_a_server() {
        let wayland = abilities_for(Desktop::Wayland, true, false);
        assert_eq!(wayland.screens.state, CaptureState::Ask);
        assert_eq!(wayland.screens.reason, "portal");
        assert_eq!(wayland.area.state, CaptureState::Ask);
        assert_eq!(wayland.windows.state, CaptureState::No);
        assert_eq!(wayland.windows.reason, "wayland-no-windows");
        assert_eq!(wayland.hide_own_windows.state, CaptureState::No);

        let no_portal = abilities_for(Desktop::Wayland, false, false);
        assert_eq!(no_portal.screens.state, CaptureState::No);
        assert_eq!(no_portal.screens.reason, "no-portal");

        let x11 = abilities_for(Desktop::X11, false, true);
        assert_eq!(x11.screens.state, CaptureState::Yes);
        assert_eq!(x11.windows.state, CaptureState::Yes);
        assert_eq!(x11.area.state, CaptureState::Yes);
        assert_eq!(x11.hide_own_windows.state, CaptureState::No);

        let missing_x11 = abilities_for(Desktop::X11, false, false);
        assert_eq!(missing_x11.screens.state, CaptureState::No);
        assert_eq!(missing_x11.screens.reason, "x11-unavailable");

        let none = abilities_for(Desktop::None, false, false);
        assert_eq!(none.screens.state, CaptureState::No);
        assert_eq!(none.screens.reason, "no-display");
    }

    #[test]
    fn x11_pixel_formats_expand_masks_and_padding() {
        let bgrx = PixelFormat {
            bits_per_pixel: 32,
            scanline_pad: 32,
            byte_order: ByteOrder::Lsb,
            red_mask: 0x00ff_0000,
            green_mask: 0x0000_ff00,
            blue_mask: 0x0000_00ff,
        };
        let data = [0x33u8, 0x22, 0x11, 0x00, 0x66, 0x55, 0x44, 0x80];
        assert_eq!(
            x11_to_rgba(2, 1, bgrx, &data).unwrap(),
            vec![0x11, 0x22, 0x33, 255, 0x44, 0x55, 0x66, 255]
        );

        let msb = PixelFormat {
            byte_order: ByteOrder::Msb,
            ..bgrx
        };
        let data = [0x00u8, 0x11, 0x22, 0x33];
        assert_eq!(x11_to_rgba(1, 1, msb, &data).unwrap(), vec![0x11, 0x22, 0x33, 255]);

        let packed = PixelFormat {
            bits_per_pixel: 24,
            scanline_pad: 32,
            byte_order: ByteOrder::Lsb,
            red_mask: 0x00ff_0000,
            green_mask: 0x0000_ff00,
            blue_mask: 0x0000_00ff,
        };
        let data = [0x33u8, 0x22, 0x11, 0xee, 0x66, 0x55, 0x44, 0xdd];
        assert_eq!(
            x11_to_rgba(1, 2, packed, &data).unwrap(),
            vec![0x11, 0x22, 0x33, 255, 0x44, 0x55, 0x66, 255]
        );

        let rgb565 = PixelFormat {
            bits_per_pixel: 16,
            scanline_pad: 16,
            byte_order: ByteOrder::Lsb,
            red_mask: 0xf800,
            green_mask: 0x07e0,
            blue_mask: 0x001f,
        };
        let data = [0x00u8, 0xf8, 0xe0, 0x07, 0x1f, 0x00];
        assert_eq!(
            x11_to_rgba(3, 1, rgb565, &data).unwrap(),
            vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255]
        );

        let deep = PixelFormat {
            bits_per_pixel: 32,
            scanline_pad: 32,
            byte_order: ByteOrder::Lsb,
            red_mask: 0x3ff0_0000,
            green_mask: 0x000f_fc00,
            blue_mask: 0x0000_03ff,
        };
        let data = [0x00u8, 0x00, 0x00, 0x20];
        assert_eq!(x11_to_rgba(1, 1, deep, &data).unwrap(), vec![128, 0, 0, 255]);

        assert!(x11_to_rgba(0, 1, bgrx, &data).is_err());
        assert!(x11_to_rgba(1, 1, bgrx, &data[..3]).is_err());
        let broken = PixelFormat {
            red_mask: 0b101,
            ..bgrx
        };
        assert!(x11_to_rgba(1, 1, broken, &[0, 0, 0, 0]).is_err());
        let overlapping = PixelFormat {
            green_mask: 0x00ff_0000,
            ..bgrx
        };
        assert!(x11_to_rgba(1, 1, overlapping, &[0, 0, 0, 0]).is_err());
        let no_blue = PixelFormat { blue_mask: 0, ..bgrx };
        assert!(x11_to_rgba(1, 1, no_blue, &[0, 0, 0, 0]).is_err());
    }

    #[test]
    fn portal_png_becomes_rgba_and_damaged_png_is_refused() {
        let source = image::RgbaImage::from_pixel(2, 1, image::Rgba([10, 20, 30, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(source)
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        let image = rgba_from_png(&bytes).unwrap();
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.rgba, vec![10, 20, 30, 255, 10, 20, 30, 255]);
        assert!(rgba_from_png(&[]).is_err());
        assert!(rgba_from_png(&bytes[..8]).is_err());
    }

    #[test]
    fn pointer_overlay_blends_and_clips() {
        let mut image = vec![0u8, 0, 255, 255, 0, 0, 255, 255];
        blend_pointer(
            (2, 1),
            &mut image,
            (0, 0),
            &Cursor {
                x: 1,
                y: 0,
                width: 1,
                height: 1,
                xhot: 0,
                yhot: 0,
                pixels: &[0x8080_0000],
            },
        )
        .unwrap();
        assert_eq!(image[0..4], [0, 0, 255, 255]);
        assert_eq!(image[4..8], [128, 0, 127, 255]);

        let mut image = vec![0u8, 0, 255, 255, 0, 0, 255, 255];
        blend_pointer(
            (2, 1),
            &mut image,
            (10, 5),
            &Cursor {
                x: 11,
                y: 5,
                width: 1,
                height: 1,
                xhot: 1,
                yhot: 0,
                pixels: &[0xff00_ff00],
            },
        )
        .unwrap();
        assert_eq!(image[0..4], [0, 255, 0, 255]);
        assert_eq!(image[4..8], [0, 0, 255, 255]);

        let mut image = vec![0u8, 0, 255, 255];
        blend_pointer(
            (1, 1),
            &mut image,
            (0, 0),
            &Cursor {
                x: 9,
                y: 9,
                width: 1,
                height: 1,
                xhot: 0,
                yhot: 0,
                pixels: &[0xffff_ffff],
            },
        )
        .unwrap();
        assert_eq!(image, vec![0, 0, 255, 255]);
        assert!(blend_pointer(
            (1, 1),
            &mut image,
            (0, 0),
            &Cursor {
                x: 0,
                y: 0,
                width: 1,
                height: 1,
                xhot: 0,
                yhot: 0,
                pixels: &[1, 2]
            }
        )
        .is_err());
        assert!(blend_pointer(
            (1, 1),
            &mut [0u8; 3],
            (0, 0),
            &Cursor {
                x: 0,
                y: 0,
                width: 1,
                height: 1,
                xhot: 0,
                yhot: 0,
                pixels: &[0xffff_ffff]
            }
        )
        .is_err());
    }

    #[test]
    fn local_portal_links_become_paths_other_links_are_refused() {
        assert_eq!(
            file_uri_path("file:///tmp/a%20b.png").unwrap(),
            PathBuf::from("/tmp/a b.png")
        );
        assert_eq!(
            file_uri_path("file://localhost/tmp/shot.png").unwrap(),
            PathBuf::from("/tmp/shot.png")
        );
        assert!(file_uri_path("http://example.com/shot.png").is_err());
        assert!(file_uri_path("file://other/tmp/shot.png").is_err());
        assert!(file_uri_path("file:///tmp/%ZZ.png").is_err());
        assert!(file_uri_path("file:///tmp/%00.png").is_err());
        assert!(file_uri_path("file://relative.png").is_err());
    }

    #[test]
    fn window_list_hides_own_invisible_and_tool_windows() {
        assert!(!window_is_offered(42, 42, true, false, 800, 600));
        assert!(window_is_offered(42, 7, true, false, 800, 600));
        assert!(window_is_offered(42, 0, true, false, 800, 600));
        assert!(!window_is_offered(42, 7, false, false, 800, 600));
        assert!(!window_is_offered(42, 7, true, true, 800, 600));
        assert!(!window_is_offered(42, 7, true, false, 0, 600));
        let source = window_source(77, "  Notes  ", -1500, 40, 800, 600, 1.0).unwrap();
        assert_eq!(source.id, "window-77");
        assert_eq!(source.name, "Notes");
        assert_eq!((source.x, source.y), (-1500, 40));
        let display = display_source(2, 1920, 1080).unwrap();
        assert_eq!(display.id, "display-2");
        assert_eq!(display.kind, CaptureSourceKind::Screen);
    }

    #[test]
    fn area_crop_keeps_only_the_selected_part() {
        let mut rgba = Vec::new();
        for y in 0..2 {
            for x in 0..3 {
                rgba.extend_from_slice(&[x, y, 9, 255]);
            }
        }
        let (w, h, cropped) = crop_rgba(3, 2, &rgba, 1, 1, 2, 1).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(cropped, vec![1, 1, 9, 255, 2, 1, 9, 255]);
        assert!(crop_rgba(3, 2, &rgba, 5, 5, 1, 1).is_err());
        assert!(crop_rgba(3, 2, &rgba[..4], 0, 0, 1, 1).is_err());

        let source = display_source(1, 3, 2).unwrap();
        let area = Area {
            x: 1.0,
            y: 1.0,
            w: 2.0,
            h: 1.0,
        };
        assert!((display_intersection(&source, &area) - 2.0).abs() < 0.001);
        let still = apply_area(
            source,
            RawImage {
                width: 3,
                height: 2,
                rgba,
            },
            Some(&area),
        )
        .unwrap();
        assert_eq!(still.source.kind, CaptureSourceKind::Area);
        assert_eq!((still.width, still.height), (2, 1));
        assert_eq!((still.source.x, still.source.y), (1, 1));
    }
}
