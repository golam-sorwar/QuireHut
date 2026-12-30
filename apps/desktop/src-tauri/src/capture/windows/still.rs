//! Windows stills through Windows Graphics Capture, with Desktop Duplication as the second way for a screen.
//! Windows 10 version 2004 (build 19041) is the oldest version where this works, because own windows are
//! left out with the capture-exclusion affinity added in that version. Older builds report no with
//! `windows-version`. The yellow border can be turned off on Windows 11 (build 22000) and later.
use crate::capture::engine::{self, Still};
use ff_core::capture::{CaptureAbility, CaptureSource, CaptureSourceKind, CaptureState};
use ff_core::{Area, FfError, Result};

pub(crate) const OLDEST_WINDOWS_BUILD: u32 = 19_041;
pub(crate) const BORDER_FREE_BUILD: u32 = 22_000;

pub(crate) fn version_supported(major: u32, minor: u32, build: u32) -> bool {
    major > 10 || (major == 10 && minor == 0 && build >= OLDEST_WINDOWS_BUILD)
}

pub(crate) fn border_can_be_hidden(build: u32) -> bool {
    build >= BORDER_FREE_BUILD
}

pub(crate) fn allowed_by_system(supported: bool, capture_supported: bool) -> CaptureAbility {
    if !supported {
        return engine::ability(CaptureState::No, "windows-version");
    }
    if !capture_supported {
        return engine::ability(CaptureState::No, "unavailable");
    }
    engine::ability(CaptureState::Yes, "ready")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rotation {
    None,
    Clockwise90,
    Clockwise180,
    Clockwise270,
}

impl Rotation {
    pub(crate) fn from_quarter_turns(turns: u8) -> Self {
        match turns % 4 {
            1 => Rotation::Clockwise90,
            2 => Rotation::Clockwise180,
            3 => Rotation::Clockwise270,
            _ => Rotation::None,
        }
    }
}

pub(crate) fn oriented_size(width: u32, height: u32, rotation: Rotation) -> (u32, u32) {
    match rotation {
        Rotation::Clockwise90 | Rotation::Clockwise270 => (height, width),
        Rotation::None | Rotation::Clockwise180 => (width, height),
    }
}

pub(crate) fn rotate_rgba(width: u32, height: u32, rgba: &[u8], rotation: Rotation) -> Result<(u32, u32, Vec<u8>)> {
    if width == 0 || height == 0 || width > 100_000 || height > 100_000 {
        return Err(FfError::invalid("the screen picture is out of range"));
    }
    let needed = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    if rgba.len() != needed {
        return Err(FfError::damaged("the screenshot could not be read"));
    }
    let (out_width, out_height) = oriented_size(width, height, rotation);
    if rotation == Rotation::None {
        return Ok((out_width, out_height, rgba.to_vec()));
    }
    let mut out = vec![0u8; needed];
    let w = width as usize;
    let h = height as usize;
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = match rotation {
                Rotation::None => (x, y),
                Rotation::Clockwise90 => (h - 1 - y, x),
                Rotation::Clockwise180 => (w - 1 - x, h - 1 - y),
                Rotation::Clockwise270 => (y, w - 1 - x),
            };
            let src = (y * w + x) * 4;
            let dst = (dy * out_width as usize + dx) * 4;
            out[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
        }
    }
    Ok((out_width, out_height, out))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HdrSpace {
    Standard,
    ScRgb,
    Pq2020,
}

pub(crate) fn hdr_space_for_color_space(code: i32) -> HdrSpace {
    match code {
        12 | 14 => HdrSpace::Pq2020,
        1 => HdrSpace::ScRgb,
        _ => HdrSpace::Standard,
    }
}

pub(crate) fn half_to_f32(bits: u16) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = ((bits >> 10) & 0x1f) as i32;
    let fraction = (bits & 0x03ff) as f32;
    match exponent {
        0 => sign * fraction * 2.0_f32.powi(-24),
        31 => {
            if fraction == 0.0 {
                sign * f32::INFINITY
            } else {
                f32::NAN
            }
        }
        _ => sign * (1.0 + fraction / 1024.0) * 2.0_f32.powi(exponent - 15),
    }
}

pub(crate) fn linear_to_srgb(value: f32) -> u8 {
    if !value.is_finite() {
        return if value > 0.0 { 255 } else { 0 };
    }
    let clamped = (value as f64).clamp(0.0, 1.0);
    let encoded = if clamped <= 0.0031308 {
        12.92 * clamped
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round().clamp(0.0, 255.0) as u8
}

pub(crate) fn pq_to_nits(value: f32) -> f32 {
    if !value.is_finite() || value <= 0.0 {
        return 0.0;
    }
    let v = (value as f64).min(1.0);
    let m1 = 2610.0 / 16384.0;
    let m2 = 2523.0 / 32.0;
    let c1 = 3424.0 / 4096.0;
    let c2 = 2413.0 / 128.0;
    let c3 = 2392.0 / 128.0;
    let p = v.powf(1.0 / m2);
    let numerator = (p - c1).max(0.0);
    let denominator = c2 - c3 * p;
    if denominator <= 0.0 {
        return 0.0;
    }
    ((numerator / denominator).powf(1.0 / m1) * 10_000.0) as f32
}

fn pq_to_sdr(value: f32) -> f32 {
    pq_to_nits(value) / 203.0
}

pub(crate) fn hdr_to_rgba(
    width: u32,
    height: u32,
    bytes_per_row: usize,
    data: &[u8],
    space: HdrSpace,
) -> Result<Vec<u8>> {
    if width == 0 || height == 0 || width > 100_000 || height > 100_000 {
        return Err(FfError::invalid("the screen picture is out of range"));
    }
    let row_bytes = (width as usize)
        .checked_mul(8)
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
    let total = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    let mut out = Vec::with_capacity(total);
    for row in 0..height as usize {
        let start = row * bytes_per_row;
        for offset in (0..row_bytes).step_by(8) {
            let px = &data[start + offset..start + offset + 8];
            let r = half_to_f32(u16::from_le_bytes([px[0], px[1]]));
            let g = half_to_f32(u16::from_le_bytes([px[2], px[3]]));
            let b = half_to_f32(u16::from_le_bytes([px[4], px[5]]));
            let (r, g, b) = match space {
                HdrSpace::Standard | HdrSpace::ScRgb => (r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)),
                HdrSpace::Pq2020 => {
                    let (r, g, b) = (pq_to_sdr(r), pq_to_sdr(g), pq_to_sdr(b));
                    (
                        r * 1.6605 - g * 0.5876 - b * 0.0728,
                        -r * 0.1246 + g * 1.1329 - b * 0.0083,
                        -r * 0.0182 - g * 0.1006 + b * 1.1187,
                    )
                }
            };
            out.push(linear_to_srgb(r));
            out.push(linear_to_srgb(g));
            out.push(linear_to_srgb(b));
            out.push(255);
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FrameFormat {
    Bgra8,
    Rgba8,
    Hdr(HdrSpace),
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
        for offset in (0..row_bytes).step_by(4) {
            let px = &data[start + offset..start + offset + 4];
            out.push(px[2]);
            out.push(px[1]);
            out.push(px[0]);
            out.push(px[3]);
        }
    }
    Ok(out)
}

fn rgba_rows(width: u32, height: u32, bytes_per_row: usize, data: &[u8]) -> Result<Vec<u8>> {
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
        out.extend_from_slice(&data[start..start + row_bytes]);
    }
    Ok(out)
}

pub(crate) fn frame_to_rgba(
    format: FrameFormat,
    width: u32,
    height: u32,
    bytes_per_row: usize,
    data: &[u8],
) -> Result<Vec<u8>> {
    match format {
        FrameFormat::Bgra8 => bgra_to_rgba(width, height, bytes_per_row, data),
        FrameFormat::Rgba8 => rgba_rows(width, height, bytes_per_row, data),
        FrameFormat::Hdr(space) => hdr_to_rgba(width, height, bytes_per_row, data, space),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MonitorGeometry {
    pub handle: usize,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub primary: bool,
    pub rotation: Rotation,
}

pub(crate) fn display_scale(dpi: u32) -> f32 {
    if dpi == 0 {
        return 1.0;
    }
    let scale = dpi as f32 / 96.0;
    if scale.is_finite() && (0.1..=20.0).contains(&scale) {
        scale
    } else {
        1.0
    }
}

fn safe_scale(scale: f32) -> f32 {
    if scale.is_finite() && (0.1..=20.0).contains(&scale) {
        scale
    } else {
        1.0
    }
}

pub(crate) fn sort_monitors(monitors: &mut [MonitorGeometry]) {
    monitors.sort_by(|a, b| {
        (!a.primary)
            .cmp(&!b.primary)
            .then_with(|| a.x.cmp(&b.x))
            .then_with(|| a.y.cmp(&b.y))
            .then_with(|| a.handle.cmp(&b.handle))
    });
}

pub(crate) fn display_source(index: usize, geometry: &MonitorGeometry) -> Result<CaptureSource> {
    let source = CaptureSource {
        id: format!("display-{index}"),
        kind: CaptureSourceKind::Screen,
        name: format!("Display {index}"),
        width: geometry.width,
        height: geometry.height,
        scale: safe_scale(geometry.scale),
        x: geometry.x,
        y: geometry.y,
    };
    source.check()?;
    Ok(source)
}

pub(crate) fn scale_at_point(monitors: &[MonitorGeometry], x: i64, y: i64) -> f32 {
    for monitor in monitors {
        let left = monitor.x as i64;
        let top = monitor.y as i64;
        let right = left + monitor.width as i64;
        let bottom = top + monitor.height as i64;
        if x >= left && x < right && y >= top && y < bottom {
            return safe_scale(monitor.scale);
        }
    }
    monitors
        .iter()
        .find(|monitor| monitor.primary)
        .or_else(|| monitors.first())
        .map(|monitor| safe_scale(monitor.scale))
        .unwrap_or(1.0)
}

pub(crate) fn window_is_offered(
    own_pid: u32,
    owner_pid: u32,
    visible: bool,
    cloaked: bool,
    tool_window: bool,
    width: i64,
    height: i64,
) -> bool {
    visible
        && !cloaked
        && !tool_window
        && owner_pid != 0
        && owner_pid != own_pid
        && (1..=100_000).contains(&width)
        && (1..=100_000).contains(&height)
}

pub(crate) fn window_source(
    hwnd: u64,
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
    let source = CaptureSource {
        id: format!("window-{hwnd}"),
        kind: CaptureSourceKind::Window,
        name,
        width,
        height,
        scale: safe_scale(scale),
        x,
        y,
    };
    source.check()?;
    Ok(source)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RawImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub(crate) fn validate_area(area: Option<&Area>) -> Result<()> {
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

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use ff_core::capture::StillAsk;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::time::{Duration, Instant};
    use windows::core::{factory, Interface, BOOL};
    use windows::Graphics::Capture::{
        Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
    };
    use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
    use windows::Graphics::DirectX::DirectXPixelFormat;
    use windows::Win32::Devices::Display::{
        DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
        DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO,
        DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_ROTATION, DISPLAYCONFIG_SOURCE_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
    };
    use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, HMODULE, HWND, LPARAM, RECT, RPC_E_CHANGED_MODE};
    use windows::Win32::Graphics::Direct3D::{
        D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_11_0,
    };
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ,
        D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION,
        D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    };
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_MODE_ROTATION, DXGI_SAMPLE_DESC};
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIAdapter, IDXGIDevice, IDXGIFactory1, IDXGIOutput6, DXGI_ERROR_WAIT_TIMEOUT,
        DXGI_OUTDUPL_FRAME_INFO,
    };
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
    };
    use windows::Win32::System::SystemInformation::{GetVersionExW, OSVERSIONINFOEXW, OSVERSIONINFOW};
    use windows::Win32::System::WinRT::Direct3D11::{
        CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
    };
    use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
        IsIconic, IsWindowVisible, SetWindowDisplayAffinity, GWL_EXSTYLE, MONITORINFOF_PRIMARY, WDA_EXCLUDEFROMCAPTURE,
        WS_EX_TOOLWINDOW,
    };

    struct Apartment {
        initialized: bool,
    }

    impl Apartment {
        fn new() -> Self {
            // SAFETY: RoInitialize takes no pointers and only prepares this thread for WinRT calls.
            let initialized = match unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
                Ok(()) => true,
                Err(error) if error.code() == RPC_E_CHANGED_MODE => false,
                Err(_) => false,
            };
            Apartment { initialized }
        }
    }

    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.initialized {
                // SAFETY: This balances the successful RoInitialize on the same thread.
                unsafe { RoUninitialize() };
            }
        }
    }

    fn os_version() -> (u32, u32, u32) {
        let mut info = OSVERSIONINFOEXW {
            dwOSVersionInfoSize: size_of::<OSVERSIONINFOEXW>() as u32,
            ..Default::default()
        };
        // SAFETY: The buffer is a zeroed OSVERSIONINFOEXW whose size field matches its full layout.
        unsafe {
            let _ = GetVersionExW(&mut info as *mut OSVERSIONINFOEXW as *mut OSVERSIONINFOW);
        }
        (info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber)
    }

    fn windows_version_error() -> FfError {
        FfError::invalid("Windows 10 version 2004 or later is needed")
    }

    fn ensure_version() -> Result<(u32, u32, u32)> {
        let (major, minor, build) = os_version();
        if version_supported(major, minor, build) {
            Ok((major, minor, build))
        } else {
            Err(windows_version_error())
        }
    }

    pub(crate) fn ability() -> CaptureAbility {
        let (major, minor, build) = os_version();
        let supported = version_supported(major, minor, build);
        let runtime = supported && GraphicsCaptureSession::IsSupported().unwrap_or(false);
        allowed_by_system(supported, runtime)
    }

    fn rotation_from_dxgi(rotation: DXGI_MODE_ROTATION) -> Rotation {
        if (1..=4).contains(&rotation.0) {
            Rotation::from_quarter_turns((rotation.0 - 1) as u8)
        } else {
            Rotation::None
        }
    }

    fn rotation_from_display_config(rotation: DISPLAYCONFIG_ROTATION) -> Rotation {
        if (1..=4).contains(&rotation.0) {
            Rotation::from_quarter_turns((rotation.0 - 1) as u8)
        } else {
            Rotation::None
        }
    }

    fn wide_before_nul(chars: &[u16]) -> Vec<u16> {
        chars.iter().copied().take_while(|c| *c != 0).collect()
    }

    fn display_rotations() -> Vec<(Vec<u16>, Rotation)> {
        let mut rotations = Vec::new();
        for _ in 0..2 {
            let mut path_count = 0u32;
            let mut mode_count = 0u32;
            // SAFETY: Both pointers are valid out-parameters for the size query.
            let size_error =
                unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count) };
            if size_error.0 != 0 || path_count == 0 || path_count > 64 || mode_count > 256 {
                return rotations;
            }
            let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
            let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
            // SAFETY: The arrays have the counts reported by GetDisplayConfigBufferSizes and stay alive for the call.
            let query_error = unsafe {
                QueryDisplayConfig(
                    QDC_ONLY_ACTIVE_PATHS,
                    &mut path_count,
                    paths.as_mut_ptr(),
                    &mut mode_count,
                    modes.as_mut_ptr(),
                    None,
                )
            };
            if query_error.0 == ERROR_INSUFFICIENT_BUFFER.0 {
                continue;
            }
            if query_error.0 != 0 {
                return rotations;
            }
            for path in paths.iter().take(path_count as usize) {
                let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                    header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                        size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                        adapterId: path.sourceInfo.adapterId,
                        id: path.sourceInfo.id,
                    },
                    viewGdiDeviceName: [0; 32],
                };
                // SAFETY: The header names this source and the buffer is large enough for the reply.
                let status = unsafe {
                    DisplayConfigGetDeviceInfo(
                        &mut source as *mut DISPLAYCONFIG_SOURCE_DEVICE_NAME as *mut DISPLAYCONFIG_DEVICE_INFO_HEADER,
                    )
                };
                if status == 0 {
                    rotations.push((
                        wide_before_nul(&source.viewGdiDeviceName),
                        rotation_from_display_config(path.targetInfo.rotation),
                    ));
                }
            }
            return rotations;
        }
        rotations
    }

    fn monitor_scale(handle: HMONITOR) -> f32 {
        let mut x = 0u32;
        let mut y = 0u32;
        // SAFETY: The monitor handle comes from the display enumeration and the DPI pointers are valid.
        let dpi = unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut x, &mut y) }.is_ok();
        if dpi && x > 0 {
            display_scale(x)
        } else {
            1.0
        }
    }

    struct RawMonitor {
        handle: HMONITOR,
        info: MONITORINFOEXW,
    }

    unsafe extern "system" fn collect_monitor(handle: HMONITOR, _hdc: HDC, _rect: *mut RECT, lparam: LPARAM) -> BOOL {
        // SAFETY: The callback receives the pointer to the caller's vector through lparam.
        let list = unsafe { &mut *(lparam.0 as *mut Vec<RawMonitor>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: The monitor handle is valid for this callback and info is sized for the full struct.
        if unsafe { GetMonitorInfoW(handle, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO) }.as_bool() {
            list.push(RawMonitor { handle, info });
        }
        BOOL(1)
    }

    fn monitors() -> Vec<MonitorGeometry> {
        let mut raw: Vec<RawMonitor> = Vec::new();
        // SAFETY: The callback can write to `raw` for the duration of the call.
        let _ = unsafe {
            EnumDisplayMonitors(
                None,
                None,
                Some(collect_monitor),
                LPARAM(&mut raw as *mut Vec<RawMonitor> as isize),
            )
        };
        let rotations = display_rotations();
        let mut list: Vec<MonitorGeometry> = raw
            .into_iter()
            .filter_map(|entry| {
                let rect = entry.info.monitorInfo.rcMonitor;
                let width = (rect.right as i64 - rect.left as i64).max(0);
                let height = (rect.bottom as i64 - rect.top as i64).max(0);
                if width == 0 || height == 0 || width > 100_000 || height > 100_000 {
                    return None;
                }
                let device = wide_before_nul(&entry.info.szDevice);
                let rotation = rotations
                    .iter()
                    .find(|(name, _)| *name == device)
                    .map(|(_, rotation)| *rotation)
                    .unwrap_or(Rotation::None);
                Some(MonitorGeometry {
                    handle: entry.handle.0 as usize,
                    x: rect.left,
                    y: rect.top,
                    width: width as u32,
                    height: height as u32,
                    scale: monitor_scale(entry.handle),
                    primary: entry.info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                    rotation,
                })
            })
            .collect();
        sort_monitors(&mut list);
        list
    }

    struct RawWindow {
        hwnd: HWND,
        title: String,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        scale: f32,
    }

    unsafe extern "system" fn collect_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: The callback receives the pointer to the caller's vector through lparam.
        let list = unsafe { &mut *(lparam.0 as *mut Vec<HWND>) };
        list.push(hwnd);
        BOOL(1)
    }

    fn window_entry(hwnd: HWND, own_pid: u32, monitors: &[MonitorGeometry]) -> Option<RawWindow> {
        let mut pid = 0u32;
        // SAFETY: The window handle comes from EnumWindows and the PID pointer is valid.
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        // SAFETY: Window state queries accept any handle from EnumWindows.
        let (visible, minimized, ex_style) = unsafe {
            (
                IsWindowVisible(hwnd).as_bool(),
                IsIconic(hwnd).as_bool(),
                GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32,
            )
        };
        let tool_window = ex_style & WS_EX_TOOLWINDOW.0 != 0;
        let mut cloaked = 0u32;
        // SAFETY: The window handle is valid and the output buffer has room for the attribute.
        let is_cloaked = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut u32 as *mut c_void,
                size_of::<u32>() as u32,
            )
            .is_ok()
                && cloaked != 0
        };
        let mut rect = RECT::default();
        // SAFETY: The window handle is valid and rect has room for the frame bounds.
        let bounds = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut rect as *mut RECT as *mut c_void,
                size_of::<RECT>() as u32,
            )
        };
        if bounds.is_err() {
            // SAFETY: The window handle is valid and rect is a valid output buffer.
            let _ = unsafe { GetWindowRect(hwnd, &mut rect) };
        }
        let width = rect.right as i64 - rect.left as i64;
        let height = rect.bottom as i64 - rect.top as i64;
        if !visible || minimized || !window_is_offered(own_pid, pid, visible, is_cloaked, tool_window, width, height) {
            return None;
        }
        // SAFETY: The window handle is valid and the length query needs no buffer.
        let length = unsafe { GetWindowTextLengthW(hwnd) };
        if length <= 0 {
            return None;
        }
        let mut buffer = vec![0u16; (length as usize + 1).min(513)];
        // SAFETY: The buffer is sized for the text length and the handle is valid.
        let copied = unsafe { GetWindowTextW(hwnd, &mut buffer) };
        if copied <= 0 {
            return None;
        }
        let title: String = String::from_utf16_lossy(&buffer[..copied as usize]).trim().to_owned();
        if title.is_empty() {
            return None;
        }
        let center_x = rect.left as i64 + width / 2;
        let center_y = rect.top as i64 + height / 2;
        let scale = scale_at_point(monitors, center_x, center_y);
        Some(RawWindow {
            hwnd,
            title,
            x: rect.left,
            y: rect.top,
            width: width as u32,
            height: height as u32,
            scale,
        })
    }

    fn windows_list(monitors: &[MonitorGeometry]) -> Vec<RawWindow> {
        let mut handles: Vec<HWND> = Vec::new();
        // SAFETY: The callback can write to `handles` for the duration of the call.
        let _ = unsafe { EnumWindows(Some(collect_window), LPARAM(&mut handles as *mut Vec<HWND> as isize)) };
        let own_pid = std::process::id();
        let mut list: Vec<RawWindow> = handles
            .into_iter()
            .filter_map(|hwnd| window_entry(hwnd, own_pid, monitors))
            .collect();
        list.sort_by(|a, b| {
            a.title
                .to_lowercase()
                .cmp(&b.title.to_lowercase())
                .then_with(|| (a.hwnd.0 as usize).cmp(&(b.hwnd.0 as usize)))
        });
        list
    }

    fn exclude_own_windows() {
        let mut handles: Vec<HWND> = Vec::new();
        // SAFETY: The callback can write to `handles` for the duration of the call.
        let _ = unsafe { EnumWindows(Some(collect_window), LPARAM(&mut handles as *mut Vec<HWND> as isize)) };
        let own_pid = std::process::id();
        for hwnd in handles {
            let mut pid = 0u32;
            // SAFETY: The window handle came from EnumWindows and the PID pointer is valid.
            unsafe {
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
            }
            if pid == own_pid {
                // SAFETY: Setting the affinity on a live own window hides it from capture on Windows 10 2004 and later.
                let _ = unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) };
            }
        }
    }

    pub(crate) fn sources() -> Result<Vec<CaptureSource>> {
        let _apartment = Apartment::new();
        ensure_version()?;
        let monitors = monitors();
        let mut sources = Vec::new();
        for (position, monitor) in monitors.iter().enumerate() {
            if let Ok(source) = display_source(position + 1, monitor) {
                sources.push(source);
            }
        }
        for entry in windows_list(&monitors) {
            if let Ok(source) = window_source(
                entry.hwnd.0 as usize as u64,
                &entry.title,
                entry.x,
                entry.y,
                entry.width,
                entry.height,
                entry.scale,
            ) {
                sources.push(source);
            }
        }
        Ok(sources)
    }

    fn create_d3d() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
        let features = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_0];
        let mut device = None;
        let mut context = None;
        // SAFETY: The option pointers are valid and the feature list lives for the call.
        unsafe {
            D3D11CreateDevice(
                None::<&IDXGIAdapter>,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&features),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }
        .map_err(|_| FfError::invalid("no graphics device is available"))?;
        let device = device.ok_or_else(|| FfError::invalid("no graphics device is available"))?;
        let context = context.ok_or_else(|| FfError::invalid("no graphics device is available"))?;
        Ok((device, context))
    }

    fn create_winrt_device() -> Result<(ID3D11Device, ID3D11DeviceContext, IDirect3DDevice)> {
        let (device, context) = create_d3d()?;
        let dxgi: IDXGIDevice = device
            .cast()
            .map_err(|_| FfError::invalid("no graphics device is available"))?;
        // SAFETY: The DXGI device is live and the call returns a new WinRT device wrapper.
        let inspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }
            .map_err(|_| FfError::invalid("no graphics device is available"))?;
        let winrt: IDirect3DDevice = inspectable
            .cast()
            .map_err(|_| FfError::invalid("no graphics device is available"))?;
        Ok((device, context, winrt))
    }

    fn frame_format(format: DXGI_FORMAT, hdr_space: HdrSpace) -> Result<FrameFormat> {
        if format == windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM
            || format == windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
        {
            Ok(FrameFormat::Bgra8)
        } else if format == windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM
            || format == windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
        {
            Ok(FrameFormat::Rgba8)
        } else if format == windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R16G16B16A16_FLOAT {
            let space = if hdr_space == HdrSpace::Standard {
                HdrSpace::ScRgb
            } else {
                hdr_space
            };
            Ok(FrameFormat::Hdr(space))
        } else {
            Err(FfError::invalid("the screen frame has an unexpected format"))
        }
    }

    struct UnmapGuard {
        context: ID3D11DeviceContext,
        texture: ID3D11Texture2D,
    }

    impl Drop for UnmapGuard {
        fn drop(&mut self) {
            // SAFETY: This balances the successful Map on the same staging texture.
            unsafe {
                self.context.Unmap(&*self.texture, 0);
            }
        }
    }

    fn read_texture(
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        texture: &ID3D11Texture2D,
        hdr_space: HdrSpace,
    ) -> Result<RawImage> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: The texture is live and desc is the correct output struct.
        unsafe { texture.GetDesc(&mut desc) };
        if desc.Width == 0 || desc.Height == 0 || desc.Width > 100_000 || desc.Height > 100_000 {
            return Err(FfError::invalid("the screen picture is out of range"));
        }
        let format = frame_format(desc.Format, hdr_space)?;
        let staging_desc = D3D11_TEXTURE2D_DESC {
            Width: desc.Width,
            Height: desc.Height,
            MipLevels: 1,
            ArraySize: 1,
            Format: desc.Format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut staging = None;
        // SAFETY: The description is valid and the output option receives a new texture.
        unsafe { device.CreateTexture2D(&staging_desc, None, Some(&mut staging)) }
            .map_err(|_| FfError::invalid("the screen frame could not be read"))?;
        let staging = staging.ok_or_else(|| FfError::invalid("the screen frame could not be read"))?;
        let staging_resource: &windows::Win32::Graphics::Direct3D11::ID3D11Resource = &staging;
        let texture_resource: &windows::Win32::Graphics::Direct3D11::ID3D11Resource = texture;
        // SAFETY: Both textures are live and share the same device and dimensions.
        unsafe {
            context.CopyResource(staging_resource, texture_resource);
        }
        let mut mapped = D3D11_MAPPED_SUBRESOURCE {
            pData: std::ptr::null_mut(),
            RowPitch: 0,
            DepthPitch: 0,
        };
        // SAFETY: The staging texture was created for CPU reading and mapped points at readable rows.
        unsafe { context.Map(&*staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)) }
            .map_err(|_| FfError::invalid("the screen frame could not be read"))?;
        let guard = UnmapGuard {
            context: context.clone(),
            texture: staging,
        };
        if mapped.pData.is_null() {
            return Err(FfError::damaged("the screenshot could not be read"));
        }
        let row_pitch = mapped.RowPitch as usize;
        let len = row_pitch
            .checked_mul(desc.Height as usize)
            .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
        // SAFETY: The mapped buffer is readable for RowPitch times Height bytes until the guard unmaps it.
        let data = unsafe { std::slice::from_raw_parts(mapped.pData.cast::<u8>(), len) };
        let rgba = frame_to_rgba(format, desc.Width, desc.Height, row_pitch, data)?;
        drop(guard);
        Ok(RawImage {
            width: desc.Width,
            height: desc.Height,
            rgba,
        })
    }

    fn find_output(hmonitor: HMONITOR) -> Result<IDXGIOutput6> {
        // SAFETY: CreateDXGIFactory1 returns a new COM factory with no input pointers.
        let factory: IDXGIFactory1 =
            unsafe { CreateDXGIFactory1() }.map_err(|_| FfError::invalid("the screen list is unavailable"))?;
        for adapter_index in 0..64 {
            // SAFETY: The factory is live and the adapter index is checked.
            let adapter = match unsafe { factory.EnumAdapters1(adapter_index) } {
                Ok(adapter) => adapter,
                Err(_) => break,
            };
            for output_index in 0..64 {
                // SAFETY: The adapter is live and the output index is checked.
                let output = match unsafe { adapter.EnumOutputs(output_index) } {
                    Ok(output) => output,
                    Err(_) => break,
                };
                // SAFETY: The output is live and GetDesc fills its descriptor.
                let desc = match unsafe { output.GetDesc() } {
                    Ok(desc) => desc,
                    Err(_) => continue,
                };
                if desc.Monitor == hmonitor {
                    return output
                        .cast::<IDXGIOutput6>()
                        .map_err(|_| FfError::invalid("the screen is unavailable"));
                }
            }
        }
        Err(FfError::invalid("the screen is unavailable"))
    }

    fn output_info(hmonitor: HMONITOR) -> Option<(HdrSpace, Rotation)> {
        let output = find_output(hmonitor).ok()?;
        // SAFETY: The output is live and supports the DXGI 1.6 descriptor.
        let desc = unsafe { output.GetDesc1() }.ok()?;
        Some((
            hdr_space_for_color_space(desc.ColorSpace.0),
            rotation_from_dxgi(desc.Rotation),
        ))
    }

    fn capture_item_for_monitor(monitor: HMONITOR) -> Result<GraphicsCaptureItem> {
        let interop: windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop =
            factory::<GraphicsCaptureItem, _>().map_err(|_| FfError::invalid("the screen is unavailable"))?;
        // SAFETY: The monitor handle is live and the factory returns a new capture item.
        unsafe { interop.CreateForMonitor(monitor) }.map_err(|_| FfError::invalid("the screen is unavailable"))
    }

    fn capture_item_for_window(hwnd: HWND) -> Result<GraphicsCaptureItem> {
        let interop: windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop =
            factory::<GraphicsCaptureItem, _>().map_err(|_| FfError::invalid("that window is not available"))?;
        // SAFETY: The window handle is live and the factory returns a new capture item.
        unsafe { interop.CreateForWindow(hwnd) }.map_err(|_| FfError::invalid("that window is not available"))
    }

    struct SessionGuard {
        frame: Direct3D11CaptureFrame,
        pool: Direct3D11CaptureFramePool,
        session: GraphicsCaptureSession,
    }

    impl Drop for SessionGuard {
        fn drop(&mut self) {
            let _ = self.frame.Close();
            let _ = self.pool.Close();
            let _ = self.session.Close();
        }
    }

    fn wgc_capture(item: &GraphicsCaptureItem, ask: &StillAsk, hdr_space: HdrSpace, build: u32) -> Result<RawImage> {
        let (device, context, winrt_device) = create_winrt_device()?;
        let size = item.Size().map_err(|_| FfError::invalid("the screen is unavailable"))?;
        if size.Width <= 0 || size.Height <= 0 || size.Width > 100_000 || size.Height > 100_000 {
            return Err(FfError::invalid("the screen picture is out of range"));
        }
        let pixel_format = if hdr_space == HdrSpace::Standard {
            DirectXPixelFormat::B8G8R8A8UIntNormalized
        } else {
            DirectXPixelFormat::R16G16B16A16Float
        };
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt_device, pixel_format, 2, size)
            .map_err(|_| FfError::invalid("the screen is unavailable"))?;
        let session = pool
            .CreateCaptureSession(item)
            .map_err(|_| FfError::invalid("the screen is unavailable"))?;
        if border_can_be_hidden(build) {
            // This asks Windows 11 to hide the yellow capture border.
            let _ = session.SetIsBorderRequired(false);
        }
        let _ = session.SetIsCursorCaptureEnabled(ask.pointer);
        session
            .StartCapture()
            .map_err(|_| FfError::invalid("the screen is unavailable"))?;
        let deadline = Instant::now() + Duration::from_secs(5);
        let frame = loop {
            match pool.TryGetNextFrame() {
                Ok(frame) => break frame,
                Err(_) => {
                    if Instant::now() >= deadline {
                        let _ = session.Close();
                        let _ = pool.Close();
                        return Err(FfError::invalid("the screen stream sent no frame"));
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
            }
        };
        let guard = SessionGuard { frame, pool, session };
        let surface = guard
            .frame
            .Surface()
            .map_err(|_| FfError::invalid("the screen frame could not be read"))?;
        let access: IDirect3DDxgiInterfaceAccess = surface
            .cast()
            .map_err(|_| FfError::invalid("the screen frame could not be read"))?;
        // SAFETY: The WinRT surface wraps a live Direct3D texture that outlives the guard.
        let texture: ID3D11Texture2D =
            unsafe { access.GetInterface() }.map_err(|_| FfError::invalid("the screen frame could not be read"))?;
        let image = read_texture(&device, &context, &texture, hdr_space)?;
        drop(guard);
        Ok(image)
    }

    fn output_for_monitor(
        hmonitor: HMONITOR,
    ) -> Result<(ID3D11Device, ID3D11DeviceContext, IDXGIOutput6, HdrSpace, Rotation)> {
        let (device, context) = create_d3d()?;
        let output = find_output(hmonitor)?;
        // SAFETY: The output is live and GetDesc1 reads its color space and rotation.
        let desc = unsafe { output.GetDesc1() }.map_err(|_| FfError::invalid("the screen is unavailable"))?;
        Ok((
            device,
            context,
            output,
            hdr_space_for_color_space(desc.ColorSpace.0),
            rotation_from_dxgi(desc.Rotation),
        ))
    }

    struct ReleaseFrameGuard {
        duplication: windows::Win32::Graphics::Dxgi::IDXGIOutputDuplication,
    }

    impl Drop for ReleaseFrameGuard {
        fn drop(&mut self) {
            // SAFETY: This balances the successful AcquireNextFrame on the duplication.
            let _ = unsafe { self.duplication.ReleaseFrame() };
        }
    }

    fn dda_capture(monitor: HMONITOR, ask: &StillAsk) -> Result<RawImage> {
        if ask.pointer {
            return Err(FfError::invalid(
                "pointer capture is not available with Desktop Duplication",
            ));
        }
        let (device, context, output, hdr_space, rotation) = output_for_monitor(monitor)?;
        // SAFETY: The output supports desktop duplication and the device is live.
        let duplication =
            unsafe { output.DuplicateOutput(&device) }.map_err(|_| FfError::invalid("the screen is unavailable"))?;
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut resource = None;
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        loop {
            // SAFETY: The duplication is live and the frame info and resource pointers are valid outputs.
            match unsafe { duplication.AcquireNextFrame(100, &mut info, &mut resource) } {
                Ok(()) => break,
                Err(error) if error.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                    if Instant::now() >= deadline {
                        return Err(FfError::invalid("the screen stream sent no frame"));
                    }
                }
                Err(_) => return Err(FfError::invalid("the screen is unavailable")),
            }
        }
        let guard = ReleaseFrameGuard { duplication };
        let resource = resource.ok_or_else(|| FfError::invalid("the screen frame could not be read"))?;
        let texture: ID3D11Texture2D = resource
            .cast()
            .map_err(|_| FfError::invalid("the screen frame could not be read"))?;
        let image = read_texture(&device, &context, &texture, hdr_space)?;
        drop(guard);
        if rotation == Rotation::None {
            return Ok(image);
        }
        let (width, height, rgba) = rotate_rgba(image.width, image.height, &image.rgba, rotation)?;
        Ok(RawImage { width, height, rgba })
    }

    fn capture_screen(monitor: &MonitorGeometry, ask: &StillAsk, build: u32) -> Result<RawImage> {
        let hmonitor = HMONITOR(monitor.handle as *mut c_void);
        let hdr_space = output_info(hmonitor)
            .map(|(space, _)| space)
            .unwrap_or(HdrSpace::Standard);
        let wgc = capture_item_for_monitor(hmonitor).and_then(|item| wgc_capture(&item, ask, hdr_space, build));
        match wgc {
            Ok(image) => Ok(image),
            Err(_) => dda_capture(hmonitor, ask),
        }
    }

    fn capture_window(entry: &RawWindow, ask: &StillAsk, build: u32) -> Result<RawImage> {
        let hdr_space = output_info_for_window(entry.hwnd)
            .map(|(space, _)| space)
            .unwrap_or(HdrSpace::Standard);
        let item = capture_item_for_window(entry.hwnd)?;
        wgc_capture(&item, ask, hdr_space, build)
    }

    fn output_info_for_window(hwnd: HWND) -> Option<(HdrSpace, Rotation)> {
        // SAFETY: The window handle is live and MonitorFromWindow maps it to a display monitor.
        let monitor = unsafe {
            windows::Win32::Graphics::Gdi::MonitorFromWindow(
                hwnd,
                windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST,
            )
        };
        output_info(monitor)
    }

    fn window_entry_by_id(id: u64, monitors: &[MonitorGeometry]) -> Result<RawWindow> {
        let target = usize::try_from(id).map_err(|_| FfError::invalid("that window is not available"))?;
        windows_list(monitors)
            .into_iter()
            .find(|entry| entry.hwnd.0 as usize == target)
            .ok_or_else(|| FfError::invalid("that window is not available"))
    }

    pub(crate) fn capture_still(ask: &StillAsk) -> Result<Vec<Still>> {
        let _apartment = Apartment::new();
        let (_, _, build) = ensure_version()?;
        validate_area(ask.area.as_ref())?;
        let monitors = monitors();
        if monitors.is_empty() {
            return Err(FfError::invalid("no screen is available"));
        }
        exclude_own_windows();
        let mut stills = Vec::new();
        if let Some(wanted) = ask.source.as_deref() {
            if let Some(rest) = wanted.strip_prefix("window-") {
                let id = rest
                    .parse::<u64>()
                    .ok()
                    .filter(|id| *id > 0)
                    .ok_or_else(|| FfError::invalid("that window is not available"))?;
                let entry = window_entry_by_id(id, &monitors)?;
                let source = window_source(
                    id,
                    &entry.title,
                    entry.x,
                    entry.y,
                    entry.width,
                    entry.height,
                    entry.scale,
                )?;
                let image = capture_window(&entry, ask, build)?;
                stills.push(apply_area(source, image, ask.area.as_ref())?);
            } else if let Some(rest) = wanted.strip_prefix("display-") {
                let index = rest
                    .parse::<usize>()
                    .ok()
                    .filter(|index| (1..=32).contains(index))
                    .ok_or_else(|| FfError::invalid("that display is not available"))?;
                let monitor = monitors
                    .get(index - 1)
                    .ok_or_else(|| FfError::invalid("that display is not available"))?;
                let source = display_source(index, monitor)?;
                let image = capture_screen(monitor, ask, build)?;
                stills.push(apply_area(source, image, ask.area.as_ref())?);
            } else {
                return Err(FfError::invalid("that capture source is not available"));
            }
        } else if let Some(area) = ask.area.as_ref() {
            let mut best: Option<(usize, f64)> = None;
            for (position, monitor) in monitors.iter().enumerate() {
                let source = display_source(position + 1, monitor)?;
                let overlap = display_intersection(&source, area);
                if overlap > 0.0 && best.is_none_or(|(_, top)| overlap > top) {
                    best = Some((position, overlap));
                }
            }
            let (position, _) = best.ok_or_else(|| FfError::invalid("the selected area is empty"))?;
            let monitor = &monitors[position];
            let source = display_source(position + 1, monitor)?;
            let image = capture_screen(monitor, ask, build)?;
            stills.push(apply_area(source, image, ask.area.as_ref())?);
        } else {
            for (position, monitor) in monitors.iter().enumerate() {
                let source = display_source(position + 1, monitor)?;
                let image = capture_screen(monitor, ask, build)?;
                stills.push(apply_area(source, image, ask.area.as_ref())?);
            }
        }
        if stills.is_empty() {
            return Err(FfError::invalid("no screen is available"));
        }
        Ok(stills)
    }
}

#[cfg(target_os = "windows")]
pub(crate) use imp::{ability, capture_still, sources};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgra_rows_with_padding_become_rgba() {
        let data = [
            1u8, 2, 3, 4, 5, 6, 7, 8, 99, 99, 99, 99, 9, 10, 11, 12, 13, 14, 15, 16, 99, 99, 99, 99,
        ];
        let rgba = bgra_to_rgba(2, 2, 12, &data).unwrap();
        assert_eq!(rgba, vec![3, 2, 1, 4, 7, 6, 5, 8, 11, 10, 9, 12, 15, 14, 13, 16]);
        assert!(bgra_to_rgba(2, 2, 6, &data).is_err());
        assert!(bgra_to_rgba(2, 2, 12, &data[..20]).is_err());
    }

    #[test]
    fn rgba_rows_with_padding_skip_the_extra_bytes() {
        let data = [1u8, 2, 3, 4, 5, 6, 7, 8, 90, 90, 90, 90];
        assert_eq!(rgba_rows(2, 1, 8, &data).unwrap(), vec![1, 2, 3, 4, 5, 6, 7, 8]);
        assert!(rgba_rows(2, 1, 6, &data).is_err());
    }

    #[test]
    fn rotations_swap_size_and_move_pixels_clockwise() {
        // A B
        let data = [1u8, 0, 0, 255, 2, 0, 0, 255];
        let (w, h, rotated) = rotate_rgba(2, 1, &data, Rotation::Clockwise90).unwrap();
        assert_eq!((w, h), (1, 2));
        assert_eq!(&rotated[0..4], &[1, 0, 0, 255]);
        assert_eq!(&rotated[4..8], &[2, 0, 0, 255]);

        let (w, h, turned) = rotate_rgba(2, 1, &data, Rotation::Clockwise270).unwrap();
        assert_eq!((w, h), (1, 2));
        assert_eq!(&turned[0..4], &[2, 0, 0, 255]);
        assert_eq!(&turned[4..8], &[1, 0, 0, 255]);

        // A B / C D
        let square = [1u8, 0, 0, 255, 2, 0, 0, 255, 3, 0, 0, 255, 4, 0, 0, 255];
        let (_, _, half) = rotate_rgba(2, 2, &square, Rotation::Clockwise180).unwrap();
        assert_eq!(half[0], 4);
        assert_eq!(half[4], 3);
        assert_eq!(half[8], 2);
        assert_eq!(half[12], 1);
        assert_eq!(oriented_size(1920, 1080, Rotation::Clockwise90), (1080, 1920));
        assert_eq!(oriented_size(1920, 1080, Rotation::Clockwise180), (1920, 1080));
        assert_eq!(oriented_size(1920, 1080, Rotation::Clockwise270), (1080, 1920));
        assert_eq!(Rotation::from_quarter_turns(5), Rotation::Clockwise90);
    }

    #[test]
    fn mixed_scale_and_negative_screens_keep_their_places() {
        let mut list = vec![
            MonitorGeometry {
                handle: 2,
                x: -1920,
                y: -200,
                width: 1920,
                height: 1080,
                scale: 1.0,
                primary: false,
                rotation: Rotation::None,
            },
            MonitorGeometry {
                handle: 1,
                x: 0,
                y: 0,
                width: 3840,
                height: 2160,
                scale: 2.0,
                primary: true,
                rotation: Rotation::None,
            },
        ];
        sort_monitors(&mut list);
        assert_eq!(list[0].handle, 1);
        let left = display_source(2, &list[1]).unwrap();
        assert_eq!(left.id, "display-2");
        assert_eq!((left.x, left.y), (-1920, -200));
        assert_eq!((left.width, left.height), (1920, 1080));
        assert_eq!(left.scale, 1.0);
        let main = display_source(1, &list[0]).unwrap();
        assert_eq!(main.scale, 2.0);
        assert_eq!(scale_at_point(&list, 100, 100), 2.0);
        assert_eq!(scale_at_point(&list, -10, 100), 1.0);
        assert_eq!(scale_at_point(&list, 9000, 9000), 2.0);
        assert_eq!(display_scale(144), 1.5);
        assert_eq!(display_scale(0), 1.0);

        let window = window_source(77, "  Notes  ", -1500, 40, 800, 600, 1.0).unwrap();
        assert_eq!(window.id, "window-77");
        assert_eq!(window.name, "Notes");
        assert_eq!((window.x, window.y), (-1500, 40));
        assert!(!window_is_offered(42, 42, true, false, false, 800, 600));
        assert!(window_is_offered(42, 7, true, false, false, 800, 600));
        assert!(!window_is_offered(42, 7, true, true, false, 800, 600));
        assert!(!window_is_offered(42, 7, true, false, true, 800, 600));
        assert!(!window_is_offered(42, 7, false, false, false, 800, 600));
        assert!(!window_is_offered(42, 7, true, false, false, 0, 600));
    }

    #[test]
    fn hdr_colours_become_normal_srgb() {
        assert_eq!(linear_to_srgb(1.0), 255);
        assert_eq!(linear_to_srgb(0.0), 0);
        assert_eq!(linear_to_srgb(0.5), 188);
        assert_eq!(linear_to_srgb(f32::INFINITY), 255);
        assert_eq!(linear_to_srgb(f32::NAN), 0);
        assert!((half_to_f32(0x3c00) - 1.0).abs() < 1e-6);
        assert!((half_to_f32(0x3800) - 0.5).abs() < 1e-6);
        assert_eq!(half_to_f32(0x0000), 0.0);
        assert!(half_to_f32(0x7c00).is_infinite());
        assert!(half_to_f32(0x7e00).is_nan());
        assert!((pq_to_nits(0.5807) - 203.0).abs() < 5.0);
        assert_eq!(pq_to_nits(0.0), 0.0);

        let pixel = [0x00, 0x3c, 0x00, 0x38, 0x00, 0x34, 0x00, 0x3c]; // 1.0, 0.5, 0.25, 1.0
        let rgba = hdr_to_rgba(1, 1, 8, &pixel, HdrSpace::ScRgb).unwrap();
        assert_eq!(rgba, vec![255, 188, 137, 255]);
        let padded = [0x00u8, 0x3c, 0x00, 0x38, 0x00, 0x34, 0x00, 0x3c, 0, 0, 0, 0];
        assert_eq!(
            hdr_to_rgba(1, 1, 12, &padded, HdrSpace::ScRgb).unwrap(),
            vec![255, 188, 137, 255]
        );
        assert!(hdr_to_rgba(1, 1, 4, &pixel, HdrSpace::ScRgb).is_err());
        assert_eq!(hdr_space_for_color_space(12), HdrSpace::Pq2020);
        assert_eq!(hdr_space_for_color_space(1), HdrSpace::ScRgb);
        assert_eq!(hdr_space_for_color_space(0), HdrSpace::Standard);
        let pq = [0x00u8, 0x34, 0x00, 0x34, 0x00, 0x34, 0x00, 0x34]; // 0.25 in PQ is bright
        let out = hdr_to_rgba(1, 1, 8, &pq, HdrSpace::Pq2020).unwrap();
        assert!(out[0] > 0);
        assert_eq!(out[3], 255);
    }

    #[test]
    fn padded_frames_of_each_format_and_area_overlap_follow_source_coordinates() {
        let bgra = [1u8, 2, 3, 4, 9, 9, 9, 9];
        assert_eq!(
            frame_to_rgba(FrameFormat::Bgra8, 1, 1, 8, &bgra).unwrap(),
            vec![3, 2, 1, 4]
        );
        let rgba = [1u8, 2, 3, 4, 9, 9, 9, 9];
        assert_eq!(
            frame_to_rgba(FrameFormat::Rgba8, 1, 1, 8, &rgba).unwrap(),
            vec![1, 2, 3, 4]
        );
        let hdr = [0x00u8, 0x3c, 0x00, 0x38, 0x00, 0x34, 0x00, 0x3c];
        assert_eq!(
            frame_to_rgba(FrameFormat::Hdr(HdrSpace::ScRgb), 1, 1, 8, &hdr).unwrap(),
            vec![255, 188, 137, 255]
        );
        let source = CaptureSource {
            id: "display-2".into(),
            kind: CaptureSourceKind::Screen,
            name: "Display 2".into(),
            width: 1920,
            height: 1080,
            scale: 1.0,
            x: -1920,
            y: 0,
        };
        let area = Area {
            x: -1000.0,
            y: 0.0,
            w: 2000.0,
            h: 500.0,
        };
        assert_eq!(display_intersection(&source, &area), 1000.0 * 500.0);
        let outside = Area {
            x: 10.0,
            y: 0.0,
            w: 100.0,
            h: 100.0,
        };
        assert_eq!(display_intersection(&source, &outside), 0.0);
    }

    #[test]
    fn area_crops_within_a_negative_origin_screen() {
        let monitor = MonitorGeometry {
            handle: 3,
            x: -1920,
            y: 0,
            width: 4,
            height: 2,
            scale: 1.0,
            primary: false,
            rotation: Rotation::None,
        };
        let source = display_source(2, &monitor).unwrap();
        let image = RawImage {
            width: 4,
            height: 2,
            rgba: vec![7u8; 4 * 2 * 4],
        };
        let area = Area {
            x: -1919.0,
            y: 1.0,
            w: 2.0,
            h: 1.0,
        };
        let still = apply_area(source, image, Some(&area)).unwrap();
        assert_eq!((still.width, still.height), (2, 1));
        assert_eq!(still.source.kind, CaptureSourceKind::Area);
        assert_eq!((still.source.x, still.source.y), (-1919, 1));
        let bad = Area {
            x: 100.0,
            y: 100.0,
            w: 10.0,
            h: 10.0,
        };
        assert!(apply_area(
            display_source(2, &monitor).unwrap(),
            RawImage {
                width: 4,
                height: 2,
                rgba: vec![0; 32],
            },
            Some(&bad)
        )
        .is_err());
        assert!(validate_area(Some(&Area {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 2.0,
        }))
        .is_err());
    }

    #[test]
    fn older_windows_reports_no_and_windows_eleven_hides_the_border() {
        assert!(version_supported(10, 0, 19_041));
        assert!(version_supported(11, 0, 22_631));
        assert!(!version_supported(10, 0, 19_040));
        assert!(!version_supported(10, 0, 18_362));
        assert!(!version_supported(6, 1, 7601));
        let old = allowed_by_system(version_supported(10, 0, 18_362), true);
        assert_eq!(old.state, CaptureState::No);
        assert_eq!(old.reason, "windows-version");
        let unavailable = allowed_by_system(true, false);
        assert_eq!(unavailable.state, CaptureState::No);
        assert_eq!(unavailable.reason, "unavailable");
        let ready = allowed_by_system(true, true);
        assert_eq!(ready.state, CaptureState::Yes);
        assert!(border_can_be_hidden(22_000));
        assert!(!border_can_be_hidden(19_045));
    }
}
