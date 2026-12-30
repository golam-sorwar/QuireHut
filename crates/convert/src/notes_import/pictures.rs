//! Pictures of a file in a form that a note can hold.
use ff_imaging::{
    decode::{decode, sniff, Source},
    geometry::orient,
    metadata::frame_count,
};
use image::{DynamicImage, ImageFormat, ImageReader};
use std::{borrow::Cow, io::Cursor};

/// Points of pictures that one import may decode, together.
pub(super) const POINTS: u64 = 400_000_000;
/// A copy without loss is kept up to this size.
const EXACT: usize = 2 << 20;

fn write(image: &DynamicImage, format: ImageFormat) -> Option<Vec<u8>> {
    let mut out = Cursor::new(vec![]);
    image.write_to(&mut out, format).ok()?;
    Some(out.into_inner())
}
/// Whether it is made of several pictures that follow each other.
pub(super) fn moves(data: &[u8]) -> bool {
    matches!(sniff(data), Some(Source::Raster(format)) if frame_count(data, format) > 1)
}
/// The picture as it is when a note can hold it, or a copy as PNG or JPEG that is small enough.
pub(super) fn fit<'a>(data: &'a [u8], spent: &mut u64) -> Option<(&'static str, Cow<'a, [u8]>)> {
    let Some(Source::Raster(format)) = sniff(data) else {
        return None;
    };
    let kind = match format {
        ImageFormat::Png => Some("png"),
        ImageFormat::Jpeg => Some("jpeg"),
        ImageFormat::WebP => Some("webp"),
        _ => None,
    };
    if let Some(kind) = kind.filter(|_| data.len() <= super::IMAGE) {
        return Some((kind, Cow::Borrowed(data)));
    }
    let (w, h) = ImageReader::with_format(Cursor::new(data), format)
        .into_dimensions()
        .ok()?;
    *spent = spent.saturating_add(u64::from(w) * u64::from(h));
    if w == 0 || h == 0 || *spent > POINTS {
        return None;
    }
    let mut picture = decode(data, None).ok()?;
    orient(&mut picture).ok()?;
    let clear = picture.has_alpha();
    let (w, h) = picture.size();
    for most in [4_096, 2_400, 1_600, 1_000] {
        let small = (w.max(h) > most).then(|| picture.image().thumbnail(most, most));
        let image = small.as_ref().unwrap_or(picture.image());
        let png = write(&DynamicImage::ImageRgba8(image.to_rgba8()), ImageFormat::Png)?;
        if png.len() <= if clear { super::IMAGE } else { EXACT } {
            return Some(("png", png.into()));
        }
        if !clear {
            let jpeg = write(&DynamicImage::ImageRgb8(image.to_rgb8()), ImageFormat::Jpeg)?;
            if jpeg.len() <= super::IMAGE {
                return Some(("jpeg", jpeg.into()));
            }
        }
    }
    None
}
