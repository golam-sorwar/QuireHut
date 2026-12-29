//! The bytes of pictures on a sheet: what a person chooses is cleaned before it goes into a workbook, and what a
//! workbook has is made small for the screen. Both come from outside, so size and pixels are limited before anything is
//! decoded.
use super::{FfError, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use ff_core::{Filter, ImageFormat};
use ff_imaging::{codec, decode, geometry, jpeg, metadata, Picture};
use image::ImageFormat as Kind;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io::{Cursor, Read, Seek},
    path::Path,
};

/// The largest file that is read, and the most pixels, in millions.
pub const BYTES: u64 = 24 << 20;
pub const PIXELS: u64 = 60;
/// A larger picture is made smaller for the workbook. Its longer side then has this many pixels.
const SIDE: u32 = 2560;
const KEPT: usize = 4 << 20;
/// What one answer to the page may take, before it is written as text.
const REPLY: usize = 600_000;

/// A chosen picture as it goes into the workbook.
#[derive(Clone)]
pub struct Photo {
    /// Made from the bytes, so that a recovery copy can say which picture it means.
    pub id: String,
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// It has fewer pixels than the file it came from.
    pub reduced: bool,
    /// Something about the camera, the place or the program was left out.
    pub cleaned: bool,
}
fn name_of(bytes: &[u8]) -> String {
    Sha256::digest(bytes)[..16].iter().map(|b| format!("{b:02x}")).collect()
}
/// Whether a text can be the name of a kept picture. It becomes the name of a file.
pub fn is_name(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
fn still() -> FfError {
    FfError::invalid("Choose a still PNG or JPEG picture.")
}
fn large() -> FfError {
    FfError::invalid(format!(
        "Choose a smaller picture. It can have {} MB and {PIXELS} million pixels.",
        BYTES >> 20
    ))
}
fn size(bytes: &[u8], kind: Kind) -> Option<(u32, u32)> {
    let (w, h) = image::ImageReader::with_format(Cursor::new(bytes), kind)
        .into_dimensions()
        .ok()?;
    (w > 0 && h > 0).then_some((w, h))
}
fn fits((w, h): (u32, u32)) -> bool {
    u64::from(w) * u64::from(h) <= PIXELS * 1_000_000
}
fn scaled(pic: &mut Picture, side: u32) -> Result<()> {
    let (w, h) = pic.size();
    let most = w.max(h);
    if most <= side {
        return Ok(());
    }
    let part = |n: u32| ((u64::from(n) * u64::from(side) / u64::from(most)) as u32).max(1);
    pic.map(|i| geometry::scale(i, (0, 0, w, h), part(w), part(h), Filter::Lanczos))
}
fn encoded(pic: &Picture, kind: ImageFormat) -> Result<Vec<u8>> {
    let settings = codec::Settings {
        quality: 88,
        lossless: false,
        progressive: false,
        full_chroma: false,
        background: [255; 4],
    };
    codec::encode(pic, kind, &settings)
}
/// The end of a JPEG file. Some phones write more pictures after it, with data of their own.
fn end_of(jpeg: &[u8]) -> usize {
    let mut at = 2;
    while let Some(head) = jpeg.get(at..at + 4) {
        if head[0] != 0xFF {
            break;
        }
        match head[1] {
            0xD9 => return at + 2,
            0xFF => at += 1,
            0x01 | 0xD0..=0xD8 => at += 2,
            mark => {
                at += 2 + usize::from(u16::from_be_bytes([head[2], head[3]]));
                if mark == 0xDA {
                    // Inside of the pixels every FF is followed by a zero or a restart mark.
                    let rest = jpeg.get(at..).unwrap_or(&[]);
                    let next = rest
                        .windows(2)
                        .position(|w| w[0] == 0xFF && !matches!(w[1], 0 | 0xFF | 0xD0..=0xD7));
                    let Some(next) = next else { break };
                    at += next;
                }
            }
        }
    }
    if jpeg.get(at..at + 2) == Some(&[0xFF, 0xD9]) {
        return at + 2;
    }
    jpeg.len()
}

/// Checks a chosen picture and takes out everything that is not the picture: the place, the camera, comments and small
/// previews. The pixels stay as they are, unless the picture is very large or was only marked as turned.
pub fn clean(data: &[u8]) -> Result<Photo> {
    if data.len() as u64 > BYTES {
        return Err(large());
    }
    let kind = image::guess_format(data)
        .ok()
        .filter(|k| matches!(k, Kind::Png | Kind::Jpeg));
    let kind = kind.ok_or_else(still)?;
    if !fits(size(data, kind).ok_or_else(still)?) {
        return Err(large());
    }
    let mut pic = decode::decode(data, None)?;
    if pic.frames.len() != 1 {
        return Err(still());
    }
    let (w, h) = pic.size();
    let reduced = w.max(h) > SIDE;
    // Office programs can't be relied on for photos that are marked as turned or that hold the colours of a printer.
    let plain = pic.orientation == 1 && (kind == Kind::Png || matches!(jpeg::components(data), Some(1 | 3)));
    if plain && !reduced {
        let own = if kind == Kind::Jpeg {
            &data[..end_of(data)]
        } else {
            data
        };
        let bytes = metadata::bare(own)?;
        // What was taken out may not have changed the picture.
        if bytes.len() <= KEPT && size(&bytes, kind) == Some((w, h)) {
            return Ok(Photo {
                id: name_of(&bytes),
                cleaned: bytes != data,
                bytes,
                width: w,
                height: h,
                reduced: false,
            });
        }
    }
    geometry::orient(&mut pic)?;
    metadata::to_srgb(&mut pic)?;
    // Only a picture with transparent parts has to stay a PNG, which is large for photos.
    let to = match kind {
        Kind::Png if pic.has_alpha() || !reduced && data.len() <= KEPT => ImageFormat::Png,
        _ => ImageFormat::Jpeg,
    };
    for side in [SIDE, 1920, 1280, 800] {
        scaled(&mut pic, side)?;
        let bytes = encoded(&pic, to)?;
        if bytes.len() <= KEPT {
            let (width, height) = pic.size();
            return Ok(Photo {
                id: name_of(&bytes),
                bytes,
                width,
                height,
                reduced: width.max(height) < w.max(h),
                cleaned: true,
            });
        }
    }
    Err(large())
}
/// Takes back a picture that was cleaned here before, such as one of a recovery copy.
pub fn again(id: &str, data: Vec<u8>) -> Result<Vec<u8>> {
    let kind = image::guess_format(&data)
        .ok()
        .filter(|k| matches!(k, Kind::Png | Kind::Jpeg));
    if data.len() > KEPT || name_of(&data) != id || !size(&data, kind.ok_or_else(still)?).is_some_and(fits) {
        return Err(still());
    }
    Ok(data)
}

/// The bytes of one part of a workbook, or nothing when it is missing or too large to be shown.
pub fn part(file: impl Read + Seek, name: &str) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(file).ok()?;
    let entry = zip.by_name(name).ok()?;
    if entry.size() > BYTES {
        return None;
    }
    let mut data = Vec::new();
    entry.take(BYTES + 1).read_to_end(&mut data).ok()?;
    (data.len() as u64 <= BYTES).then_some(data)
}
pub fn read(path: &Path) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    std::fs::File::open(path)?.take(BYTES + 1).read_to_end(&mut data)?;
    if data.len() as u64 > BYTES {
        return Err(large());
    }
    Ok(data)
}
/// A small copy for the screen, without the parts that are cut off at the left, top, right and bottom. Nothing is said
/// about why a picture can't be shown, as the page shows its description then.
pub fn shown(data: &[u8], cut: Option<[f64; 4]>, side: u32) -> Option<Value> {
    use decode::Source;
    let Some(Source::Raster(kind)) = decode::sniff(data) else {
        return None;
    };
    if kind == Kind::Ico || !size(data, kind).is_some_and(fits) {
        return None;
    }
    let mut pic = decode::decode(data, None).ok()?;
    pic.frames.truncate(1);
    if let Some([l, t, r, b]) = cut {
        let (w, h) = pic.size();
        let at = |part: f64, n: u32| (part * f64::from(n)).round() as u32;
        let (x, y) = (at(l, w).min(w - 1), at(t, h).min(h - 1));
        let (across, down) = (
            (w - x).saturating_sub(at(r, w)).max(1),
            (h - y).saturating_sub(at(b, h)).max(1),
        );
        geometry::crop(&mut pic, x, y, across, down).ok()?;
    }
    for side in [side.clamp(64, 1600), 800, 400] {
        scaled(&mut pic, side).ok()?;
        // Colours that can't be understood are shown as they are.
        let _ = metadata::to_srgb(&mut pic);
        let (kind, name) = match pic.has_alpha() {
            true => (ImageFormat::Png, "png"),
            false => (ImageFormat::Jpeg, "jpeg"),
        };
        let bytes = encoded(&pic, kind).ok()?;
        if bytes.len() <= REPLY {
            let text = STANDARD.encode(bytes);
            return Some(json!({ "data": format!("data:image/{name};base64,{text}") }));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, Rgb, RgbImage, Rgba, RgbaImage};

    fn written(image: DynamicImage, kind: Kind) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image.write_to(&mut out, kind).unwrap();
        out.into_inner()
    }
    fn colours(w: u32, h: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(w, h, |x, y| Rgb([(x * 7) as u8, (y * 5) as u8, 90])))
    }
    /// A photo with a place, a camera, a comment and more after its end, and how it is held.
    fn photo(turn: u8) -> Vec<u8> {
        let plain = written(colours(64, 40), Kind::Jpeg);
        let entry = |tag: u16, kind: u16, n: u32, value: [u8; 4]| {
            [&tag.to_be_bytes()[..], &kind.to_be_bytes(), &n.to_be_bytes(), &value].concat()
        };
        let mut tiff = b"MM\0*\0\0\0\x08\0\x03".to_vec();
        tiff.extend(entry(0x010F, 2, 4, *b"Cam\0"));
        tiff.extend(entry(0x0112, 3, 1, [0, turn, 0, 0]));
        tiff.extend(entry(0x8825, 4, 1, [0, 0, 0, 50]));
        tiff.extend([0; 4]);
        tiff.extend([0, 1]);
        tiff.extend(entry(1, 2, 2, *b"N\0\0\0"));
        tiff.extend([0; 4]);
        let part = |mark: u8, body: Vec<u8>| {
            let n = (body.len() as u16 + 2).to_be_bytes();
            [vec![0xFF, mark, n[0], n[1]], body].concat()
        };
        let exif = part(0xE1, [b"Exif\0\0".to_vec(), tiff].concat());
        let words = part(0xFE, b"written at home".to_vec());
        let mut all = plain[..2].to_vec();
        all.extend(exif);
        all.extend(words);
        all.extend(&plain[2..]);
        all.extend(b"SECOND-PICTURE-WITH-A-PLACE");
        all
    }
    #[test]
    fn a_picture_without_anything_else_in_it_keeps_every_byte() {
        for kind in [Kind::Png, Kind::Jpeg] {
            let data = written(colours(60, 40), kind);
            let made = clean(&data).unwrap();
            assert!(made.bytes == data, "{kind:?}");
            assert_eq!(
                (made.width, made.height, made.cleaned, made.reduced),
                (60, 40, false, false)
            );
            assert!(is_name(&made.id));
            assert_eq!(again(&made.id, made.bytes.clone()).unwrap(), data);
            assert!(again(&"0".repeat(32), made.bytes).is_err());
        }
    }
    #[test]
    fn place_camera_and_comments_stay_out_while_the_pixels_stay_the_same() {
        let data = photo(1);
        assert!(metadata::raw_exif(&data).is_some_and(|e| metadata::has_gps(&e)));
        let made = clean(&data).unwrap();
        assert!(made.cleaned && !made.reduced);
        assert!(metadata::raw_exif(&made.bytes).is_none());
        for word in [&b"Cam"[..], b"written at home", b"SECOND-PICTURE", b"Exif"] {
            assert!(!made.bytes.windows(word.len()).any(|w| w == word));
        }
        let pixels = |b: &[u8]| image::load_from_memory(b).unwrap().to_rgb8().into_raw();
        assert!(pixels(&made.bytes) == pixels(&data));
    }
    #[test]
    fn a_photo_that_is_marked_as_turned_is_really_turned() {
        let made = clean(&photo(6)).unwrap();
        assert_eq!((made.width, made.height), (40, 64));
        assert!(metadata::raw_exif(&made.bytes).is_none());
    }
    #[test]
    fn a_very_large_picture_is_made_smaller_and_others_are_refused() {
        let made = clean(&written(colours(3000, 30), Kind::Png)).unwrap();
        assert_eq!((made.width, made.height, made.reduced), (2560, 25, true));
        assert!(clean(b"GIF89a").is_err());
        assert!(clean(b"<svg xmlns='http://www.w3.org/2000/svg'/>").is_err());
        assert!(clean(&vec![0; BYTES as usize + 1]).is_err());
        // It says that it has more pixels than anyone can decode.
        let mut lying = written(colours(8, 8), Kind::Png);
        lying[16..24].copy_from_slice(&[0, 1, 0, 0, 0, 1, 0, 0]);
        let said = clean(&lying).err().unwrap().to_string();
        assert!(
            said.contains("million pixels") || said.contains("PNG or JPEG"),
            "{said}"
        );
        assert!(shown(&lying, None, 800).is_none());
        let half = &written(colours(80, 80), Kind::Jpeg)[..700];
        assert!(clean(half).is_err());
    }
    #[test]
    fn a_picture_for_the_screen_is_small_and_leaves_out_what_is_cut_off() {
        let look = |v: Value| {
            let text = v["data"].as_str().unwrap().split_once(',').unwrap().1.to_owned();
            image::load_from_memory(&STANDARD.decode(text).unwrap()).unwrap()
        };
        let data = written(colours(1000, 500), Kind::Png);
        let whole = look(shown(&data, None, 200).unwrap());
        assert_eq!((whole.width(), whole.height()), (200, 100));
        let cut = look(shown(&data, Some([0.5, 0., 0., 0.2]), 1600).unwrap());
        assert_eq!((cut.width(), cut.height()), (500, 400));
        let clear = RgbaImage::from_pixel(20, 20, Rgba([1, 2, 3, 0]));
        let clear = shown(&written(DynamicImage::ImageRgba8(clear), Kind::Png), None, 200).unwrap();
        assert!(clear["data"].as_str().unwrap().starts_with("data:image/png"));
        assert!(shown(b"\xd7\xcd\xc6\x9a", None, 200).is_none());
    }
}
