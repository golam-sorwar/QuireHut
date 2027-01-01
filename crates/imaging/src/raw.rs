//! Camera RAW photos. The free decoders have licences that do not fit, so the system reads them on macOS and
//! Windows. Everywhere else, or when the system can't, the largest JPEG preview inside the file is used.
use crate::{decode, metadata, Frame, Picture};
use ff_core::{FfError, Result};
use image::{DynamicImage, ImageFormat, ImageReader};
use std::io::Cursor;

/// A preview taken out of the file is shown instead of the sensor data.
const PREVIEW_WARN: &str = "raw-preview-used";
const PREVIEW_MSG: &str = "This is the preview from the camera, not the full RAW photo.";

/// Decodes a camera RAW file.
pub fn decode_raw(bytes: &[u8], pic: &mut Picture) -> Result<()> {
    // On systems that ship a decoder for camera files, prefer the real image.
    #[cfg(any(target_os = "macos", windows))]
    {
        if let Ok(()) = system_read(bytes, pic) {
            return Ok(());
        }
    }
    // Fall back to the largest embedded JPEG preview.
    let jpeg = embedded_jpeg(bytes)?;
    let mut preview = crate::empty("jpeg");
    decode_raster_jpeg(jpeg, &mut preview)?;
    // Keep the RAW identity on the outer picture, but take the preview pixels.
    pic.frames = preview.frames;
    pic.icc = preview.icc;
    pic.exif = preview.exif;
    pic.ppi = preview.ppi;
    pic.orientation = preview.orientation;
    pic.touched = true;
    pic.warnings.extend(preview.warnings);
    pic.warn(PREVIEW_WARN, PREVIEW_MSG);
    Ok(())
}

#[cfg(any(target_os = "macos", windows))]
fn system_read(bytes: &[u8], pic: &mut Picture) -> Result<()> {
    #[cfg(all(not(feature = "heif"), any(target_os = "macos", windows)))]
    {
        let s = crate::system::read(bytes, true)?;
        let mut image = s.image;
        // RAW files are TIFF-based; read orientation from EXIF/TIFF if present.
        pic.exif = metadata::raw_exif(bytes);
        pic.ppi = pic.exif.as_deref().and_then(metadata::exif_ppi);
        pic.orientation = pic.exif.as_deref().and_then(metadata::orientation).unwrap_or(1);
        if s.turn != 1 {
            image = crate::geometry::upright(&image, s.turn);
        } else if pic.orientation != 1 {
            // The system decoder handed pixels as stored; turn them upright once.
            image = crate::geometry::upright(&image, pic.orientation);
            pic.orientation = 1;
        } else {
            // Try TIFF orientation for TIFF-based RAWs.
            let tiff_turn = tiff_orientation(bytes);
            if tiff_turn != 1 {
                image = crate::geometry::upright(&image, tiff_turn);
            }
        }
        pic.icc = s.icc;
        pic.frames.push(Frame { image, delay_ms: 0 });
        return Ok(());
    }
    #[cfg(not(all(not(feature = "heif"), any(target_os = "macos", windows))))]
    {
        let _ = (bytes, pic);
        Err(FfError::unsupported("camera raw"))
    }
}

#[cfg(all(not(feature = "heif"), any(target_os = "macos", windows)))]
fn tiff_orientation(bytes: &[u8]) -> u8 {
    let dir = metadata::tiff_offsets(bytes).first().copied().unwrap_or(0);
    let val = metadata::tiff_entry(bytes, dir, 274).unwrap_or(1) as u8;
    if (1..=8).contains(&val) {
        val
    } else {
        1
    }
}

fn decode_raster_jpeg(bytes: &[u8], pic: &mut Picture) -> Result<()> {
    // Decode JPEG preview using the normal image pipeline.
    let (w, h) = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Jpeg)
        .into_dimensions()
        .map_err(|e| FfError::damaged(e.to_string()))?;
    decode::check_budget(w, h, 4, 3)?;
    pic.exif = metadata::raw_exif(bytes);
    pic.orientation = pic.exif.as_deref().and_then(metadata::orientation).unwrap_or(1);
    let img = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Jpeg)
        .decode()
        .map_err(|e| FfError::damaged(e.to_string()))?;
    let img = match img {
        DynamicImage::ImageRgba8(_) | DynamicImage::ImageRgba16(_) => img,
        DynamicImage::ImageLuma16(_)
        | DynamicImage::ImageLumaA16(_)
        | DynamicImage::ImageRgb16(_)
        | DynamicImage::ImageRgb32F(_)
        | DynamicImage::ImageRgba32F(_) => DynamicImage::ImageRgba16(img.into_rgba16()),
        _ => DynamicImage::ImageRgba8(img.into_rgba8()),
    };
    pic.frames.push(Frame {
        image: img,
        delay_ms: 0,
    });
    Ok(())
}

fn tiff_longs(bytes: &[u8], directory: u32, tag: u16) -> Vec<u32> {
    let le = bytes.starts_with(b"II");
    let num = |i: usize, n: usize| -> Option<u64> {
        let v = bytes.get(i..i.checked_add(n)?)?;
        Some(if le {
            v.iter().rev().fold(0u64, |a, b| a << 8 | *b as u64)
        } else {
            v.iter().fold(0u64, |a, b| a << 8 | *b as u64)
        })
    };
    let at = directory as usize;
    let Some((ty, count, data)) = (0..num(at, 2).unwrap_or(0) as usize)
        .map(|i| at + 2 + i * 12)
        .find(|e| num(*e, 2) == Some(tag as u64))
        .and_then(|e| {
            let ty = num(e + 2, 2)? as u16;
            let count = num(e + 4, 4)? as usize;
            let size = match ty {
                3 => count.checked_mul(2)?,
                4 => count.checked_mul(4)?,
                _ => count,
            };
            let data = if size <= 4 { e + 8 } else { num(e + 8, 4)? as usize };
            Some((ty, count, data))
        })
    else {
        return vec![];
    };
    (0..count)
        .filter_map(|i| match ty {
            3 => num(data + i * 2, 2).map(|v| v as u32),
            4 => num(data + i * 4, 4).map(|v| v as u32),
            _ => None,
        })
        .collect()
}

/// Finds the largest JPEG preview inside a TIFF-based camera file.
fn embedded_jpeg(bytes: &[u8]) -> Result<&[u8]> {
    const MAX_DIRS: usize = 256;
    const MAX_JPEG: usize = 256 * 1024 * 1024;
    // Collect candidate directories: main chain + SubIFD pointers from each.
    let mut dirs: Vec<u32> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let push = |d: u32, dirs: &mut Vec<u32>, seen: &mut std::collections::HashSet<u32>| {
        if d as usize >= bytes.len() {
            return;
        }
        if dirs.len() >= MAX_DIRS {
            return;
        }
        if seen.insert(d) {
            dirs.push(d);
        }
    };
    for d in metadata::tiff_offsets(bytes).into_iter().take(MAX_DIRS) {
        push(d, &mut dirs, &mut seen);
    }
    // Also follow SubIFD tag (330) from discovered directories.
    let mut i = 0;
    while i < dirs.len() && dirs.len() < MAX_DIRS {
        let d = dirs[i];
        i += 1;
        for sub in tiff_longs(bytes, d, 330) {
            push(sub, &mut dirs, &mut seen);
        }
    }
    let mut best: Option<(usize, usize)> = None; // (offset, len)
    for d in dirs.iter().copied().take(MAX_DIRS) {
        let Some(off) = metadata::tiff_entry(bytes, d, 513) else {
            continue;
        };
        let Some(len) = metadata::tiff_entry(bytes, d, 514) else {
            continue;
        };
        let off = off as usize;
        let len = len as usize;
        if len == 0 || len > MAX_JPEG {
            continue;
        }
        let Some(end) = off.checked_add(len) else { continue };
        let Some(slice) = bytes.get(off..end) else { continue };
        if !slice.starts_with(&[0xFF, 0xD8]) {
            continue;
        }
        match best {
            Some((_, best_len)) if best_len >= len => {}
            _ => best = Some((off, len)),
        }
    }
    let (off, len) = best.ok_or_else(|| FfError::unsupported("camera raw"))?;
    bytes
        .get(off..off + len)
        .ok_or_else(|| FfError::unsupported("camera raw"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_tiff_with_jpeg_preview(jpeg: &[u8]) -> Vec<u8> {
        // Minimal little-endian TIFF with one IFD pointing to embedded JPEG at tag 513/514.
        let mut b = Vec::new();
        b.extend_from_slice(b"II*\0");
        b.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset
        b.extend_from_slice(&2u16.to_le_bytes());
        // Entry 1: tag 513 (JPEGInterchangeFormat), type LONG(4), count 1
        b.extend_from_slice(&513u16.to_le_bytes());
        b.extend_from_slice(&4u16.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        let jpeg_off_pos = b.len();
        b.extend_from_slice(&0u32.to_le_bytes()); // placeholder
                                                  // Entry 2: tag 514 (JPEGInterchangeFormatLength), type LONG(4), count 1
        b.extend_from_slice(&514u16.to_le_bytes());
        b.extend_from_slice(&4u16.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&(jpeg.len() as u32).to_le_bytes());
        // next IFD offset
        b.extend_from_slice(&0u32.to_le_bytes());
        while b.len() % 2 != 0 {
            b.push(0);
        }
        let jpeg_off = b.len() as u32;
        b[jpeg_off_pos..jpeg_off_pos + 4].copy_from_slice(&jpeg_off.to_le_bytes());
        b.extend_from_slice(jpeg);
        b
    }

    fn make_dng_with_jpeg_preview(jpeg: &[u8]) -> Vec<u8> {
        // DNG-like TIFF (has DNGVersion tag 50706) with an embedded JPEG preview.
        let mut b = Vec::new();
        b.extend_from_slice(b"II*\0");
        b.extend_from_slice(&8u32.to_le_bytes());
        let entries: u16 = 3;
        b.extend_from_slice(&entries.to_le_bytes());
        // tag 513 JPEGInterchangeFormat
        b.extend_from_slice(&513u16.to_le_bytes());
        b.extend_from_slice(&4u16.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        let jpeg_off_pos = b.len();
        b.extend_from_slice(&0u32.to_le_bytes());
        // tag 514 JPEGInterchangeFormatLength
        b.extend_from_slice(&514u16.to_le_bytes());
        b.extend_from_slice(&4u16.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&(jpeg.len() as u32).to_le_bytes());
        // tag 50706 DNGVersion, type BYTE(1), count 4, value inline
        b.extend_from_slice(&50706u16.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&4u32.to_le_bytes());
        b.extend_from_slice(&[1, 4, 0, 0]);
        // next IFD
        b.extend_from_slice(&0u32.to_le_bytes());
        while b.len() % 2 != 0 {
            b.push(0);
        }
        let jpeg_off = b.len() as u32;
        b[jpeg_off_pos..jpeg_off_pos + 4].copy_from_slice(&jpeg_off.to_le_bytes());
        b.extend_from_slice(jpeg);
        b
    }

    fn tiny_jpeg() -> Vec<u8> {
        let img = image::RgbImage::from_fn(8, 6, |x, y| image::Rgb([x as u8 * 20, y as u8 * 30, 90]));
        let mut c = std::io::Cursor::new(vec![]);
        img.write_to(&mut c, image::ImageFormat::Jpeg).unwrap();
        c.into_inner()
    }

    #[test]
    fn made_up_dng_opens_preview_with_warning() {
        let jpeg = tiny_jpeg();
        let dng = make_dng_with_jpeg_preview(&jpeg);
        let src = crate::decode::sniff(&dng).expect("sniff");
        assert_eq!(src, crate::decode::Source::Raw);
        let pic = crate::decode::decode(&dng, None).expect("decode");
        assert_eq!(pic.size(), (8, 6));
        assert!(pic.warnings.iter().any(|w| w.code == "raw-preview-used"));
    }

    #[test]
    fn embedded_jpeg_is_found() {
        let jpeg = tiny_jpeg();
        let tiff = make_tiff_with_jpeg_preview(&jpeg);
        let found = embedded_jpeg(&tiff).unwrap();
        assert_eq!(found, jpeg.as_slice());
    }

    #[test]
    fn broken_directory_is_rejected() {
        let mut bad = Vec::new();
        bad.extend_from_slice(b"II*\0");
        bad.extend_from_slice(&8u32.to_le_bytes());
        bad.extend_from_slice(&2u16.to_le_bytes());
        bad.extend_from_slice(&513u16.to_le_bytes());
        bad.extend_from_slice(&4u16.to_le_bytes());
        bad.extend_from_slice(&1u32.to_le_bytes());
        bad.extend_from_slice(&999999u32.to_le_bytes());
        bad.extend_from_slice(&514u16.to_le_bytes());
        bad.extend_from_slice(&4u16.to_le_bytes());
        bad.extend_from_slice(&1u32.to_le_bytes());
        bad.extend_from_slice(&100u32.to_le_bytes());
        bad.extend_from_slice(&0u32.to_le_bytes());
        assert!(embedded_jpeg(&bad).is_err());
    }

    #[test]
    fn loop_between_directories_stops() {
        let mut b = Vec::new();
        b.extend_from_slice(b"II*\0");
        b.extend_from_slice(&8u32.to_le_bytes()); // IFD0 at 8
        b.extend_from_slice(&0u16.to_le_bytes());
        b.extend_from_slice(&26u32.to_le_bytes()); // next -> 26
        while b.len() < 26 {
            b.push(0);
        }
        b.extend_from_slice(&0u16.to_le_bytes());
        b.extend_from_slice(&8u32.to_le_bytes()); // loop back to 8
        let r = embedded_jpeg(&b);
        assert!(r.is_err());
    }

    #[test]
    fn huge_size_is_rejected() {
        let mut b = Vec::new();
        b.extend_from_slice(b"II*\0");
        b.extend_from_slice(&8u32.to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&513u16.to_le_bytes());
        b.extend_from_slice(&4u16.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&64u32.to_le_bytes()); // offset
        b.extend_from_slice(&514u16.to_le_bytes());
        b.extend_from_slice(&4u16.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&u32::MAX.to_le_bytes()); // absurd length
        b.extend_from_slice(&0u32.to_le_bytes());
        while b.len() < 64 {
            b.push(0);
        }
        b.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0x00]);
        assert!(embedded_jpeg(&b).is_err());
    }

    #[test]
    fn subifd_array_finds_jpeg() {
        let jpeg = tiny_jpeg();
        let mut b = Vec::new();
        b.extend_from_slice(b"II*\0");
        b.extend_from_slice(&8u32.to_le_bytes()); // IFD0
        b.extend_from_slice(&1u16.to_le_bytes()); // 1 entry
        b.extend_from_slice(&330u16.to_le_bytes()); // SubIFDs
        b.extend_from_slice(&4u16.to_le_bytes()); // LONG
        b.extend_from_slice(&2u32.to_le_bytes()); // count 2
        let array_pos_slot = b.len();
        b.extend_from_slice(&0u32.to_le_bytes()); // array offset
        b.extend_from_slice(&0u32.to_le_bytes()); // next IFD
        while b.len() % 2 != 0 {
            b.push(0);
        }
        let sub1 = b.len() as u32;
        b.extend_from_slice(&0u16.to_le_bytes()); // subifd1: no entries
        b.extend_from_slice(&0u32.to_le_bytes());
        let sub2 = b.len() as u32;
        b.extend_from_slice(&2u16.to_le_bytes()); // subifd2: 2 entries
        b.extend_from_slice(&513u16.to_le_bytes());
        b.extend_from_slice(&4u16.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        let jpeg_off_pos = b.len();
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&514u16.to_le_bytes());
        b.extend_from_slice(&4u16.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&(jpeg.len() as u32).to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        while b.len() % 2 != 0 {
            b.push(0);
        }
        let jpeg_off = b.len() as u32;
        b[jpeg_off_pos..jpeg_off_pos + 4].copy_from_slice(&jpeg_off.to_le_bytes());
        b.extend_from_slice(&jpeg);
        let array_pos = b.len() as u32;
        b[array_pos_slot..array_pos_slot + 4].copy_from_slice(&array_pos.to_le_bytes());
        b.extend_from_slice(&sub1.to_le_bytes());
        b.extend_from_slice(&sub2.to_le_bytes());
        let found = embedded_jpeg(&b).unwrap();
        assert_eq!(found, jpeg.as_slice());
    }
}
