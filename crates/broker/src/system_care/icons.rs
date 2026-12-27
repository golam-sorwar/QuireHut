//! Resolve only app inventory tokens. Never accept a path, an icon resource or a shell command from the page.
use crate::Broker;
use serde::Serialize;
use std::time::{Duration, Instant};
use ts_rs::TS;

const SIDE: u32 = 48;
const LIMIT: usize = 24;

#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareIcon {
    token: String,
    data_url: String,
}

fn acceptable(tokens: &[String]) -> bool {
    (1..=LIMIT).contains(&tokens.len())
        && tokens
            .iter()
            .all(|t| t.len() == 16 && t.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub(crate) fn read(_broker: &Broker, tokens: &[String]) -> Vec<CareIcon> {
    if !acceptable(tokens) {
        return Vec::new();
    }
    #[cfg(target_os = "linux")]
    let viewer = ff_jobs::Viewer::new(_broker.worker_path().to_path_buf(), _broker.scratch.clone());
    let epoch = super::apps::icon_generation();
    let until = Instant::now() + Duration::from_secs(3);
    super::apps::icon_sources(tokens)
        .into_iter()
        .take_while(|_| epoch == super::apps::icon_generation() && Instant::now() < until)
        .filter_map(|(token, path)| {
            #[cfg(target_os = "linux")]
            let image = linux_icon(_broker, &viewer, &path, until)?;
            #[cfg(not(target_os = "linux"))]
            let image = native_icon(&path)?;
            Some(CareIcon {
                token,
                data_url: encode(&image)?,
            })
        })
        .collect()
}

fn encode(image: &image::RgbaImage) -> Option<String> {
    if image.dimensions() != (SIDE, SIDE) || image.pixels().all(|p| p[3] == 0) {
        return None;
    }
    let mut png = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut png);
    image::ImageEncoder::write_image(encoder, image.as_raw(), SIDE, SIDE, image::ExtendedColorType::Rgba8).ok()?;
    Some(ff_mail::store::png_data_url(&png))
}

#[cfg(any(target_os = "macos", windows, test))]
fn straight_alpha(mut image: image::RgbaImage) -> image::RgbaImage {
    for pixel in image.pixels_mut() {
        let alpha = u32::from(pixel[3]);
        if alpha > 0 && alpha < 255 {
            for c in &mut pixel.0[..3] {
                *c = ((u32::from(*c) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    image
}

#[cfg(target_os = "macos")]
fn native_icon(path: &str) -> Option<image::RgbaImage> {
    use objc2::rc::{autoreleasepool, Retained};
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
    use std::ffi::c_void;
    #[repr(C)]
    struct Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
        fn CGColorSpaceRelease(space: *mut c_void);
        fn CGBitmapContextCreate(
            bytes: *mut c_void,
            w: usize,
            h: usize,
            bits: usize,
            row: usize,
            space: *mut c_void,
            info: u32,
        ) -> *mut c_void;
        fn CGContextDrawImage(context: *mut c_void, rect: Rect, image: *const c_void);
        fn CGContextRelease(context: *mut c_void);
    }
    autoreleasepool(|_| {
        let side = SIDE as usize;
        let size = SIDE as f64;
        let mut frame = NSRect::new(NSPoint::new(0., 0.), NSSize::new(size, size));
        let icon = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(path));
        let mut result = image::RgbaImage::new(SIDE, SIDE);
        // SAFETY: ask AppKit for a representation of an existing local application.
        // The image and exact RGBA backing allocation outlive the drawing context.
        unsafe {
            let cg = icon.CGImageForProposedRect_context_hints(&raw mut frame, None, None)?;
            let space = CGColorSpaceCreateDeviceRGB();
            if space.is_null() {
                return None;
            }
            // kCGImageAlphaPremultipliedLast with explicit 32-bit big-endian byte order.
            let context = CGBitmapContextCreate(result.as_mut_ptr().cast(), side, side, 8, 4 * side, space, 0x4001);
            CGColorSpaceRelease(space);
            if context.is_null() {
                return None;
            }
            CGContextDrawImage(
                context,
                Rect {
                    x: 0.,
                    y: 0.,
                    w: size,
                    h: size,
                },
                Retained::as_ptr(&cg).cast(),
            );
            CGContextRelease(context);
        }
        Some(straight_alpha(result))
    })
}

// A registered resource can contain a signed numeric index. Anything resembling an
// argument, expansion, network reference or device path stays outside the icon loader.
#[cfg(any(windows, test))]
fn resource(s: &str) -> Option<(&str, i32)> {
    let (path, index) = match s.rsplit_once(',') {
        Some((path, index)) => (path, index.trim().parse::<i32>().ok()?),
        None => (s, 0),
    };
    let path = path.trim();
    let path = path.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(path);
    let b = path.as_bytes();
    if !(4..=260).contains(&b.len())
        || !b[0].is_ascii_alphabetic()
        || &b[1..3] != b":\\"
        || path[3..].contains([':', '/', '"', '%', '\0'])
        || path[3..]
            .split('\\')
            .any(|n| n.is_empty() || n.starts_with('.') || n.ends_with(['.', ' ']) || n.contains(" --"))
        || !(-65535..=65535).contains(&index)
        || index == -1
    {
        return None;
    }
    if ![".exe", ".ico", ".dll"]
        .iter()
        .any(|suffix| path.to_ascii_lowercase().ends_with(suffix))
    {
        return None;
    }
    Some((path, index))
}

#[cfg(windows)]
fn native_icon(name: &str) -> Option<image::RgbaImage> {
    use std::{
        mem::size_of,
        path::{Path, PathBuf},
        ptr::null_mut,
    };
    use windows_sys::Win32::{
        Graphics::Gdi::*,
        UI::{
            Shell::ExtractIconExW,
            WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL},
        },
    };
    let (path, index) = resource(name)?;
    let candidate = Path::new(path);
    if !["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .iter()
        .filter_map(std::env::var_os)
        .any(|base| candidate.starts_with(PathBuf::from(base)))
        || !super::apps::fixed_drive(candidate)
    {
        return None;
    }
    for p in candidate.ancestors().filter(|p| p.parent().is_some()) {
        let m = std::fs::symlink_metadata(p).ok()?;
        if !super::ordinary(&m) || (p == candidate && (!m.is_file() || m.len() > 256 << 20)) {
            return None;
        }
    }
    let file: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let mut result = image::RgbaImage::new(SIDE, SIDE);
    let mut icon = null_mut();
    let mut pixels = null_mut();
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIDE as i32,
            biHeight: -(SIDE as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: extract only an icon, never launch the registered program. The top-down
    // DIB has exactly SIDE * SIDE * 4 bytes. Restore the selected GDI object before release.
    unsafe {
        if ExtractIconExW(file.as_ptr(), index, &mut icon, null_mut(), 1) != 1 || icon.is_null() {
            return None;
        }
        let dc = CreateCompatibleDC(null_mut());
        if !dc.is_null() {
            let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
            if !bmp.is_null() {
                if !pixels.is_null() {
                    let old = SelectObject(dc, bmp);
                    if !old.is_null() && old as isize != -1 {
                        pixels.cast::<u8>().write_bytes(0, result.len());
                        if DrawIconEx(dc, 0, 0, icon, SIDE as i32, SIDE as i32, 0, null_mut(), DI_NORMAL) != 0
                            && GdiFlush() != 0
                        {
                            std::ptr::copy_nonoverlapping(pixels.cast::<u8>(), result.as_mut_ptr(), result.len());
                        }
                        SelectObject(dc, old);
                    }
                }
                DeleteObject(bmp);
            }
            DeleteDC(dc);
        }
        DestroyIcon(icon);
    }
    for p in result.pixels_mut() {
        p.0.swap(0, 2);
    }
    Some(straight_alpha(result))
}

#[cfg(target_os = "linux")]
fn linux_icon(broker: &Broker, viewer: &ff_jobs::Viewer, name: &str, until: Instant) -> Option<image::RgbaImage> {
    use std::{fs, os::unix::fs::MetadataExt};
    // Match the desktop ID in trusted system icon directories. Never interpret a
    // launcher command, a user-supplied path, SVG or a remote icon reference.
    if !super::apps::displayable(name) {
        return None;
    }
    for root in [
        "/usr/share/icons/hicolor/48x48/apps",
        "/usr/share/icons/hicolor/64x64/apps",
        "/usr/share/icons/hicolor/128x128/apps",
        "/usr/share/icons/hicolor/256x256/apps",
        "/usr/share/pixmaps",
    ] {
        let path = std::path::Path::new(root).join(format!("{name}.png"));
        let Ok(m) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !m.is_file()
            || m.len() > 512 * 1024
            || !path.ancestors().all(|p| {
                fs::symlink_metadata(p).is_ok_and(|s| s.uid() == 0 && s.mode() & 0o022 == 0 && !s.is_symlink())
            })
        {
            continue;
        }
        let mut file = fs::File::open(&path).ok()?;
        if super::key(&file.metadata().ok()?) != super::key(&m) {
            return None;
        }
        let image = super::duplicates::system_icon(broker, viewer, &mut file, m.len(), until)?;
        if image.height() != image.width() {
            return None;
        }
        return Some(image::imageops::resize(
            &image,
            SIDE,
            SIDE,
            image::imageops::FilterType::Triangle,
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_small_batch_of_opaque_app_tokens_is_accepted() {
        let key = "a0a0a0a0a0a0a0a0".to_string();
        assert!(acceptable(std::slice::from_ref(&key)));
        assert!(!acceptable(&vec![key; 25]));
        assert!(!acceptable(&["c:/anything/file".into()]));
    }
    #[test]
    fn icon_sources_cannot_be_scripts_devices_or_network_paths() {
        assert_eq!(
            resource(r#""C:\Program Files\App\App.exe",-42"#),
            Some((r"C:\Program Files\App\App.exe", -42))
        );
        for source in [
            r"\\server\app.exe",
            r"C:\..\app.exe",
            r"C:\file.exe --run",
            r"C:\bad.exe:other.exe",
            r"\\?\C:\a.dll",
            r"C:\%HOME%\app.exe",
            r"C:\trap.exe,0 /run",
        ] {
            assert!(resource(source).is_none());
        }
    }
    #[test]
    fn only_visible_fixed_size_images_are_sent_to_the_page() {
        assert!(encode(&image::RgbaImage::new(SIDE, SIDE)).is_none());
        let img = straight_alpha(image::RgbaImage::from_pixel(SIDE, SIDE, image::Rgba([32, 0, 0, 64])));
        assert_eq!(img[(0, 0)][0], 128);
        assert!(encode(&img).unwrap().starts_with("data:image/png;base64,"));
    }
}
