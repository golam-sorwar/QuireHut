//! Turns a rough guess of the subject into a clean cut: detail from the picture, a settled edge, and brush strokes.
use crate::{decode::check_budget, geometry, overlay, Picture};
use ff_core::{FfError, MaskEdge, MaskStroke, Result};
use image::{imageops::FilterType, DynamicImage, GrayImage, RgbaImage};

/// Longest side at which the edge is matched with the picture; finer structure comes from the picture itself.
const GUIDE: u32 = 1024;
/// The guess comes from a picture of this size, so its edge is off by a part of one of its pixels.
const SIDE: u32 = 320;

/// Average over a square window, by running sums.
pub(crate) fn blur(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let pass = |v: &[f32], w: usize, h: usize| {
        // Rows are averaged and written as columns, so two passes cover both directions.
        let mut out = vec![0.0; v.len()];
        for y in 0..h {
            let row = &v[y * w..(y + 1) * w];
            let mut sum: f64 = row[..r.min(w)].iter().map(|v| *v as f64).sum();
            for x in 0..w {
                if x + r < w {
                    sum += row[x + r] as f64;
                }
                if x > r {
                    sum -= row[x - r - 1] as f64;
                }
                let n = (x + r).min(w - 1) - x.saturating_sub(r) + 1;
                out[x * h + y] = (sum / n as f64) as f32;
            }
        }
        out
    };
    pass(&pass(v, w, h), h, w)
}

fn plane(v: Vec<f32>, w: u32, h: u32) -> Result<image::ImageBuffer<image::Luma<f32>, Vec<f32>>> {
    image::ImageBuffer::from_raw(w, h, v).ok_or_else(|| FfError::damaged("mask"))
}

/// Lets the mask follow the brightness of the picture where both change together.
fn follow(img: &DynamicImage, mask: &GrayImage) -> Result<GrayImage> {
    let (w, h) = (img.width(), img.height());
    let k = (GUIDE as f32 / w.max(h) as f32).min(1.0);
    let (sw, sh) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
    let small = geometry::scale(img, (0, 0, w, h), sw, sh, ff_core::Filter::Bicubic)?.to_luma8();
    let rough = image::imageops::resize(mask, sw, sh, FilterType::CatmullRom);
    let unit = |i: &GrayImage| i.iter().map(|v| *v as f32 / 255.0).collect::<Vec<_>>();
    let (i, mut p) = (unit(&small), unit(&rough));
    let (nw, nh) = (sw as usize, sh as usize);
    // As wide as the guess may be off, which comes from a picture of some hundred pixels.
    let r = (sw.max(sh) as usize / 32).max(2);
    let mean = |v: &[f32]| blur(v, nw, nh, r);
    let times = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).collect::<Vec<_>>();
    let (mi, mii) = (mean(&i), mean(&times(&i, &i)));
    let (mut a, mut b) = (vec![], vec![]);
    // Each round starts from a better guess, so the edge moves onto the one in the picture.
    for _ in 0..3 {
        let (mp, mip) = (mean(&p), mean(&times(&i, &p)));
        a = (0..i.len())
            .map(|n| (mip[n] - mi[n] * mp[n]) / (mii[n] - mi[n] * mi[n] + 1e-4))
            .collect();
        b = (0..i.len()).map(|n| mp[n] - a[n] * mi[n]).collect();
        (a, b) = (mean(&a), mean(&b));
        p = (0..i.len()).map(|n| (a[n] * i[n] + b[n]).clamp(0.0, 1.0)).collect();
    }
    let grow = |v: Vec<f32>| -> Result<_> {
        Ok(image::imageops::resize(
            &plane(mean(&v), sw, sh)?,
            w,
            h,
            FilterType::Triangle,
        ))
    };
    let (a, b) = (grow(a)?, grow(b)?);
    let full = img.to_luma8();
    Ok(GrayImage::from_fn(w, h, |x, y| {
        let v = a.get_pixel(x, y)[0] * full.get_pixel(x, y)[0] as f32 / 255.0 + b.get_pixel(x, y)[0];
        image::Luma([(v.clamp(0.0, 1.0) * 255.0).round() as u8])
    }))
}

/// Refine the uncertain band of the upscaled mask against full-resolution colours.
/// Delay writes by one radius so every sample comes from the original mask.
fn refine(img: &RgbaImage, mask: &mut GrayImage) {
    let (w, h) = img.dimensions();
    let r = (w.min(h) / SIDE).clamp(3, 16);
    let stride = w as usize;
    let mut rows = vec![0u8; stride * (r + 1) as usize];
    let row = |y: u32| (y % (r + 1)) as usize * stride;
    for y in 0..h {
        for x in 0..w {
            let k = mask[(x, y)][0];
            rows[row(y) + x as usize] = if (16..=239).contains(&k) && img[(x, y)][3] != 0 {
                guided_alpha(img, mask, x, y, r, k)
            } else {
                k
            };
        }
        if y >= r {
            let start = (y - r) as usize * stride;
            let source = row(y - r);
            mask.as_mut()[start..start + stride].copy_from_slice(&rows[source..source + stride]);
        }
    }
    for y in h.saturating_sub(r)..h {
        let start = y as usize * stride;
        let source = row(y);
        mask.as_mut()[start..start + stride].copy_from_slice(&rows[source..source + stride]);
    }
}

/// Estimate alpha by projecting onto a local background-to-foreground colour line.
/// Ignore edges without confident samples on both sides, low contrast and colours
/// outside the line (e.g. a patterned shirt) rather than inventing detail.
fn guided_alpha(img: &RgbaImage, mask: &GrayImage, x: u32, y: u32, r: u32, k: u8) -> u8 {
    let rgb = |x, y| {
        let [a, b, c, _] = img[(x, y)].0;
        [a as f32, b as f32, c as f32]
    };
    let mut fg = None;
    let mut bg = None;
    for yy in [y.saturating_sub(r), y, (y + r).min(img.height() - 1)] {
        for xx in [x.saturating_sub(r), x, (x + r).min(img.width() - 1)] {
            if img[(xx, yy)][3] < 224 {
                continue;
            }
            let confidence = mask[(xx, yy)][0];
            if confidence >= 240 {
                fg = Some(rgb(xx, yy));
            }
            if confidence <= 15 {
                bg = Some(rgb(xx, yy));
            }
        }
    }
    let (Some(fg), Some(bg)) = (fg, bg) else { return k };
    let diff = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let line = diff(fg, bg);
    let delta = diff(rgb(x, y), bg);
    let contrast = dot(line, line);
    if contrast < 48. * 48. {
        return k;
    }
    let alpha = (dot(delta, line) / contrast).clamp(0., 1.);
    let residual = diff(delta, line.map(|v| v * alpha));
    let trust = 0.72 * (1. - dot(residual, residual) / (40. * 40.)).max(0.);
    (k as f32 * (1. - trust) + 255. * alpha * trust).round() as u8
}

/// What belongs to the subject, from 0 to 255 for every pixel of `img`. `guess` may have any size.
pub fn settle(img: &DynamicImage, guess: &GrayImage, edge: &MaskEdge, strokes: &[MaskStroke]) -> Result<GrayImage> {
    if !(0.0..=100.0).contains(&edge.soft) || !(-100.0..=100.0).contains(&edge.grow) {
        return Err(FfError::invalid("the edge settings are outside their range"));
    }
    let (w, h) = (img.width(), img.height());
    check_budget(w, h, 16, 1)?;
    let mut m = if edge.fine {
        follow(img, guess)?
    } else {
        image::imageops::resize(guess, w, h, FilterType::CatmullRom)
    };
    match img {
        DynamicImage::ImageRgba8(i) => refine(i, &mut m),
        i => refine(&i.to_rgba8(), &mut m),
    }
    // A gentle curve settles nearly solid and nearly empty areas without hardening the edge.
    let (centre, half) = (
        0.5 - edge.grow / 100.0 * 0.42,
        (edge.soft / 50.0 * 0.42).clamp(0.02, 0.84),
    );
    let settled: Vec<u8> = (0..=255u32)
        .map(|v| {
            let t = ((v as f32 / 255.0 - centre + half) / (2.0 * half)).clamp(0.0, 1.0);
            (255.0 * t * t * (3.0 - 2.0 * t)).round() as u8
        })
        .collect();
    m.iter_mut().for_each(|v| *v = settled[*v as usize]);
    paint(&mut m, strokes)?;
    Ok(m)
}

/// The same for a mask that was measured at every pixel. In the middle, the settings leave it as it is.
pub fn adjust(m: &mut GrayImage, edge: &MaskEdge, strokes: &[MaskStroke]) -> Result<()> {
    if !(0.0..=100.0).contains(&edge.soft) || !(-100.0..=100.0).contains(&edge.grow) {
        return Err(FfError::invalid("the edge settings are outside their range"));
    }
    let (centre, half) = (0.5 - edge.grow / 100.0 * 0.42, (edge.soft / 100.0).max(0.02));
    m.iter_mut().for_each(|v| {
        let t = ((*v as f32 / 255.0 - centre + half) / (2.0 * half)).clamp(0.0, 1.0);
        // Nothing stays nothing and all stays all, whatever the edge does.
        if !matches!(*v, 0 | 255) {
            *v = (255.0 * t).round() as u8;
        }
    });
    paint(m, strokes)
}

/// Brush strokes have the last word, in the order they were made.
pub fn paint(m: &mut GrayImage, strokes: &[MaskStroke]) -> Result<()> {
    let (w, h) = m.dimensions();
    let points: usize = strokes.iter().map(|s| s.points.len()).sum();
    if points > 200_000 {
        return Err(FfError::invalid("too many brush strokes"));
    }
    // Neighbouring strokes of one kind are drawn together.
    for run in strokes.chunk_by(|a, b| a.keep == b.keep) {
        let mut body = String::new();
        for s in run {
            let fine = |v: f32| v.is_finite() && v.abs() < 10.0;
            if s.points.is_empty()
                || !(0.0..=1.0).contains(&s.width)
                || s.points.iter().any(|p| !fine(p.x) || !fine(p.y))
            {
                return Err(FfError::invalid("a brush stroke is outside the picture"));
            }
            let line = (s.width * w.min(h) as f32).max(1.0);
            let at = |p: &ff_core::Point| format!("{} {}", p.x * w as f32, p.y * h as f32);
            let mut d = format!("M{}", at(&s.points[0]));
            // A tap is a dot, which needs a line of no length.
            for p in s
                .points
                .iter()
                .skip(1)
                .chain((s.points.len() == 1).then_some(&s.points[0]))
            {
                d += &format!("L{}", at(p));
            }
            body += &format!(
                r##"<path d="{d}" fill="none" stroke="#fff" stroke-width="{line}" stroke-linecap="round" stroke-linejoin="round"/>"##
            );
        }
        let layer = overlay::drawn(&body, w, h)?;
        for (v, p) in m.iter_mut().zip(layer.pixels()) {
            let a = p[3] as u32;
            *v = ((*v as u32 * (255 - a) + if run[0].keep { 255 * a } else { 0 } + 127) / 255) as u8;
        }
    }
    Ok(())
}

fn linear_mask(w: u32, h: u32, spec: &ff_core::PartMask) -> Result<GrayImage> {
    let (from, to) = match (&spec.from, &spec.to) {
        (Some(a), Some(b)) => (a, b),
        _ => return Err(FfError::invalid("a linear mask needs two points")),
    };
    for p in [from, to] {
        if !p.x.is_finite() || !p.y.is_finite() || p.x.abs() > 10.0 || p.y.abs() > 10.0 {
            return Err(FfError::invalid("a mask point is outside the picture"));
        }
    }
    let (dx, dy) = ((to.x - from.x) * w as f32, (to.y - from.y) * h as f32);
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-6 {
        return Err(FfError::invalid("a linear mask needs two different points"));
    }
    Ok(GrayImage::from_fn(w, h, |x, y| {
        let t = ((x as f32 + 0.5 - from.x * w as f32) * dx + (y as f32 + 0.5 - from.y * h as f32) * dy) / len2;
        image::Luma([(t.clamp(0.0, 1.0) * 255.0).round() as u8])
    }))
}

fn radial_mask(w: u32, h: u32, spec: &ff_core::PartMask) -> Result<GrayImage> {
    let centre = spec
        .centre
        .as_ref()
        .ok_or_else(|| FfError::invalid("a round mask needs a centre"))?;
    let radius = spec
        .radius
        .ok_or_else(|| FfError::invalid("a round mask needs a radius"))?;
    for (v, name) in [(centre.x, "centre"), (centre.y, "centre"), (radius, "radius")] {
        if !v.is_finite() || v.abs() > 10.0 {
            return Err(FfError::invalid(format!("a mask {name} is outside the picture")));
        }
    }
    if !(0.0..=10.0).contains(&radius) || radius <= 0.0 {
        return Err(FfError::invalid("a round mask needs a radius larger than zero"));
    }
    let (cx, cy) = (centre.x * w as f32, centre.y * h as f32);
    let r = radius * w.min(h) as f32;
    let soft = spec.soft.clamp(0.0, 100.0);
    let inner = (r * (1.0 - soft / 100.0)).max(0.0);
    Ok(GrayImage::from_fn(w, h, |x, y| {
        let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
        let v = if d <= inner {
            1.0
        } else if d >= r {
            0.0
        } else {
            1.0 - (d - inner) / (r - inner).max(1e-6)
        };
        image::Luma([(v.clamp(0.0, 1.0) * 255.0).round() as u8])
    }))
}

fn luminance_mask(img: &DynamicImage, spec: &ff_core::PartMask) -> Result<GrayImage> {
    let (low, high) = match (spec.low, spec.high) {
        (Some(a), Some(b)) => (a, b),
        _ => return Err(FfError::invalid("a brightness mask needs a range")),
    };
    for v in [low, high] {
        if !v.is_finite() || !(0.0..=1.0).contains(&v) {
            return Err(FfError::invalid("a brightness mask range must be from 0 to 1"));
        }
    }
    if low > high {
        return Err(FfError::invalid("a brightness mask range is empty"));
    }
    let soft = spec.soft.clamp(0.0, 100.0) / 100.0 * 0.25;
    let luma = img.to_luma8();
    let (w, h) = luma.dimensions();
    Ok(GrayImage::from_fn(w, h, |x, y| {
        let yv = luma.get_pixel(x, y)[0] as f32 / 255.0;
        let v = if soft <= 0.0 {
            if yv >= low && yv <= high {
                1.0
            } else {
                0.0
            }
        } else {
            let a = ((yv - (low - soft)) / soft).clamp(0.0, 1.0);
            let b = ((high + soft - yv) / soft).clamp(0.0, 1.0);
            a.min(b)
        };
        image::Luma([(v * 255.0).round() as u8])
    }))
}

/// Builds a mask for one part of a picture. Subject/background are handled by the worker.
pub fn part_mask(img: &DynamicImage, spec: &ff_core::PartMask) -> Result<GrayImage> {
    use ff_core::PartKind;
    let (w, h) = (img.width(), img.height());
    check_budget(w, h, 16, 1)?;
    let mut m = match spec.kind {
        PartKind::Brush => GrayImage::new(w, h),
        PartKind::Linear => linear_mask(w, h, spec)?,
        PartKind::Radial => radial_mask(w, h, spec)?,
        PartKind::Luminance => luminance_mask(img, spec)?,
        PartKind::Subject | PartKind::Background => {
            return Err(FfError::invalid("this mask needs the subject model"));
        }
    };
    // A brush is the base mask. On other masks the strokes are corrections to the softened edge.
    if matches!(spec.kind, PartKind::Brush) {
        paint(&mut m, &spec.strokes)?;
    }
    if !matches!(spec.kind, PartKind::Radial | PartKind::Luminance) {
        let soft = spec.soft.clamp(0.0, 100.0);
        if soft > 0.0 {
            let r = ((soft / 100.0) * (w.min(h) as f32 * 0.08)).round() as usize;
            if r > 0 {
                let v: Vec<f32> = m.iter().map(|v| *v as f32 / 255.0).collect();
                let b = blur(&v, w as usize, h as usize, r);
                m = GrayImage::from_fn(w, h, |x, y| {
                    image::Luma([(b[y as usize * w as usize + x as usize].clamp(0.0, 1.0) * 255.0).round() as u8])
                });
            }
        }
    }
    if !matches!(spec.kind, PartKind::Brush) {
        paint(&mut m, &spec.strokes)?;
    }
    if spec.invert {
        for v in m.iter_mut() {
            *v = 255 - *v;
        }
    }
    Ok(m)
}

/// Blends `changed` over `original` where `mask` is not zero. Where the mask is
/// zero the original pixel is kept exactly.
pub fn blend(original: &DynamicImage, changed: &DynamicImage, mask: &GrayImage) -> Result<DynamicImage> {
    let size = (original.width(), original.height());
    if size != (changed.width(), changed.height()) || size != mask.dimensions() {
        return Err(FfError::invalid("the mask belongs to another picture"));
    }
    macro_rules! go {
        ($o:expr, $c:expr, $t:ty, $kind:path) => {{
            let mut out = $o;
            for (x, y, px) in out.enumerate_pixels_mut() {
                let a = mask.get_pixel(x, y)[0];
                if a == 0 {
                    continue;
                }
                let cp = $c.get_pixel(x, y);
                if a == 255 {
                    *px = *cp;
                    continue;
                }
                let a = a as f32 / 255.0;
                let b = 1.0 - a;
                for i in 0..4 {
                    px[i] = (px[i] as f32 * b + cp[i] as f32 * a).round() as $t;
                }
            }
            $kind(out)
        }};
    }
    Ok(match (original, changed) {
        (DynamicImage::ImageRgba16(o), DynamicImage::ImageRgba16(c)) => {
            go!(o.clone(), c, u16, DynamicImage::ImageRgba16)
        }
        (DynamicImage::ImageRgba8(o), DynamicImage::ImageRgba8(c)) => {
            go!(o.clone(), c, u8, DynamicImage::ImageRgba8)
        }
        (o, c) => {
            let o8 = o.to_rgba8();
            let c8 = c.to_rgba8();
            go!(o8, &c8, u8, DynamicImage::ImageRgba8)
        }
    })
}

/// Applies an adjustment only where the mask is not zero. Outside the mask the
/// original pixels stay exactly as they were.
pub fn apply_part(pic: &mut Picture, settings: &ff_core::Adjust, m: &GrayImage) -> Result<()> {
    if pic.frames.is_empty() {
        return Err(FfError::invalid("the picture has no image"));
    }
    let mut changed = pic.clone();
    crate::adjust::adjust(&mut changed, settings)?;
    if changed.frames.len() != pic.frames.len() {
        return Err(FfError::invalid("the adjustment changed the picture"));
    }
    for (orig, adj) in pic.frames.iter_mut().zip(changed.frames) {
        let mm = if m.dimensions() == (orig.image.width(), orig.image.height()) {
            std::borrow::Cow::Borrowed(m)
        } else {
            std::borrow::Cow::Owned(image::imageops::resize(
                m,
                orig.image.width(),
                orig.image.height(),
                FilterType::Triangle,
            ))
        };
        orig.image = blend(&orig.image, &adj.image, mm.as_ref())?;
    }
    pic.touched = true;
    Ok(())
}

/// Removes what the mask leaves out, or replaces it with a colour.
pub fn cut(pic: &mut Picture, mask: &GrayImage, fill: Option<[u8; 4]>) -> Result<()> {
    pic.map(|i| lay(i, mask, fill, None))
}

/// One frame over nothing, a colour, or a picture of the same size. The depth of the frame is kept.
pub fn lay(
    img: &DynamicImage,
    mask: &GrayImage,
    fill: Option<[u8; 4]>,
    behind: Option<&DynamicImage>,
) -> Result<DynamicImage> {
    let size = (img.width(), img.height());
    if size != mask.dimensions() || behind.is_some_and(|b| (b.width(), b.height()) != size) {
        return Err(FfError::invalid("the mask belongs to another picture"));
    }
    let behind = behind.map(DynamicImage::to_rgba16);
    let under = |x, y| match &behind {
        Some(b) => Some(b.get_pixel(x, y).0.map(|v| v as f32 / 257.0)),
        None => fill.map(|c| c.map(f32::from)),
    };
    macro_rules! go {
        ($i:expr, $t:ty, $kind:path) => {{
            let one = <$t>::MAX as f32 / 255.0;
            let mut img = $i;
            for (x, y, px) in img.enumerate_pixels_mut() {
                let a = px[3] as f32 / one * mask.get_pixel(x, y)[0] as f32 / 255.0;
                let Some(c) = under(x, y) else {
                    px[3] = (a * one).round() as $t;
                    continue;
                };
                // The picture lies over a background that may itself let something through.
                let b = c[3] * (1.0 - a / 255.0);
                if a + b > 0.0 {
                    for i in 0..3 {
                        px[i] = ((px[i] as f32 * a + c[i] * one * b) / (a + b)).round() as $t;
                    }
                }
                px[3] = ((a + b) * one).round() as $t;
            }
            $kind(img)
        }};
    }
    Ok(match img {
        DynamicImage::ImageRgba16(i) => go!(i.clone(), u16, DynamicImage::ImageRgba16),
        i => go!(i.to_rgba8(), u8, DynamicImage::ImageRgba8),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Luma, Rgba};

    fn composite(img: &mut RgbaImage, mask: &mut GrayImage, fill: Option<[u8; 4]>) {
        refine(img, mask);
        let mut p = crate::empty("png");
        p.frames.push(crate::Frame {
            image: DynamicImage::ImageRgba8(img.clone()),
            delay_ms: 0,
        });
        cut(&mut p, mask, fill).unwrap();
        *img = p.image().to_rgba8();
    }

    #[test]
    fn resolves_a_one_pixel_strand_without_erasing_soft_edges() {
        let mut img = RgbaImage::from_fn(11, 5, |x, _| {
            let v = match x {
                0..=3 | 6 => 220,
                4 => 120,
                _ => 20,
            };
            Rgba([v, v, v, 255])
        });
        let mut mask = GrayImage::from_fn(11, 5, |x, _| {
            Luma([match x {
                0..=3 => 255,
                4..=6 => 128,
                _ => 0,
            }])
        });
        composite(&mut img, &mut mask, None);
        for y in 0..5 {
            assert!(img[(6, y)][3] > 210);
            assert!(img[(5, y)][3] < 45);
            assert!(img[(4, y)][3].abs_diff(128) <= 2);
        }
    }

    #[test]
    fn translucent_fill_and_existing_alpha_are_respected() {
        let mut img = RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 128]));
        let mut mask = GrayImage::from_pixel(1, 1, Luma([255]));
        composite(&mut img, &mut mask, Some([0, 0, 255, 128]));
        assert_eq!(img[(0, 0)], Rgba([170, 0, 85, 192]));
        let mut transparent = RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 0]));
        composite(&mut transparent, &mut mask, None);
        assert_eq!(transparent[(0, 0)][3], 0);
    }

    #[test]
    fn flat_colour_and_unrelated_texture_leave_the_mask_unchanged() {
        for colour in [[180, 0, 0, 255], [0, 0, 0, 255]] {
            let mut img = RgbaImage::from_pixel(9, 1, Rgba([0, 0, 0, 255]));
            img[(4, 0)] = Rgba([0, 255, 0, 255]);
            img[(6, 0)] = Rgba(colour);
            let mut mask = GrayImage::from_fn(9, 1, |x, _| {
                Luma([if x == 4 {
                    128
                } else if x < 4 {
                    0
                } else {
                    255
                }])
            });
            let old = mask.clone();
            refine(&img, &mut mask);
            assert_eq!(mask, old);
        }
    }

    fn test_pic(w: u32, h: u32, px: [u8; 4]) -> crate::Picture {
        let mut p = crate::empty("png");
        p.frames.push(crate::Frame {
            image: DynamicImage::ImageRgba8(RgbaImage::from_pixel(w, h, Rgba(px))),
            delay_ms: 0,
        });
        p
    }

    fn bright() -> ff_core::Adjust {
        ff_core::Adjust {
            brightness: 100.0,
            ..Default::default()
        }
    }

    fn part(kind: ff_core::PartKind) -> ff_core::PartMask {
        ff_core::PartMask {
            kind,
            ..Default::default()
        }
    }

    #[test]
    fn brush_mask_changes_only_selected_pixels() {
        let mut p = test_pic(20, 10, [100, 100, 100, 255]);
        let mut spec = part(ff_core::PartKind::Brush);
        spec.strokes = vec![ff_core::MaskStroke {
            keep: true,
            width: 0.3,
            points: vec![ff_core::Point { x: 0.1, y: 0.5 }, ff_core::Point { x: 0.2, y: 0.5 }],
        }];
        let m = part_mask(p.image(), &spec).unwrap();
        let before = p.image().to_rgba8();
        apply_part(&mut p, &bright(), &m).unwrap();
        let after = p.image().to_rgba8();
        assert!(after.get_pixel(2, 5)[0] > before.get_pixel(2, 5)[0]);
        assert_eq!(after.get_pixel(18, 5)[0], before.get_pixel(18, 5)[0]);
    }

    #[test]
    fn linear_gradient_mask_changes_one_side() {
        let mut p = test_pic(20, 10, [100, 100, 100, 255]);
        let mut spec = part(ff_core::PartKind::Linear);
        spec.from = Some(ff_core::Point { x: 0.3, y: 0.0 });
        spec.to = Some(ff_core::Point { x: 0.7, y: 0.0 });
        let m = part_mask(p.image(), &spec).unwrap();
        let before = p.image().to_rgba8();
        apply_part(&mut p, &bright(), &m).unwrap();
        let after = p.image().to_rgba8();
        assert_eq!(after.get_pixel(0, 5)[0], before.get_pixel(0, 5)[0]);
        assert!(after.get_pixel(19, 5)[0] > before.get_pixel(19, 5)[0]);
    }

    #[test]
    fn radial_mask_changes_centre_not_corners() {
        let mut p = test_pic(41, 41, [100, 100, 100, 255]);
        let mut spec = part(ff_core::PartKind::Radial);
        spec.centre = Some(ff_core::Point { x: 0.5, y: 0.5 });
        spec.radius = Some(0.2);
        let m = part_mask(p.image(), &spec).unwrap();
        let before = p.image().to_rgba8();
        apply_part(&mut p, &bright(), &m).unwrap();
        let after = p.image().to_rgba8();
        assert!(after.get_pixel(20, 20)[0] > before.get_pixel(20, 20)[0]);
        assert_eq!(after.get_pixel(0, 0)[0], before.get_pixel(0, 0)[0]);
    }

    #[test]
    fn luminance_mask_selects_bright_range() {
        let mut p = crate::empty("png");
        let img = RgbaImage::from_fn(20, 10, |x, _| {
            if x < 10 {
                Rgba([20, 20, 20, 255])
            } else {
                Rgba([220, 220, 220, 255])
            }
        });
        p.frames.push(crate::Frame {
            image: DynamicImage::ImageRgba8(img),
            delay_ms: 0,
        });
        let mut spec = part(ff_core::PartKind::Luminance);
        spec.low = Some(0.7);
        spec.high = Some(1.0);
        let m = part_mask(p.image(), &spec).unwrap();
        let before = p.image().to_rgba8();
        apply_part(&mut p, &bright(), &m).unwrap();
        let after = p.image().to_rgba8();
        assert_eq!(after.get_pixel(2, 5)[0], before.get_pixel(2, 5)[0]);
        assert!(after.get_pixel(18, 5)[0] > before.get_pixel(18, 5)[0]);
    }

    #[test]
    fn invert_reverses_mask() {
        let mut p = test_pic(20, 10, [100, 100, 100, 255]);
        let mut spec = part(ff_core::PartKind::Brush);
        spec.invert = true;
        spec.strokes = vec![ff_core::MaskStroke {
            keep: true,
            width: 0.3,
            points: vec![ff_core::Point { x: 0.1, y: 0.5 }, ff_core::Point { x: 0.2, y: 0.5 }],
        }];
        let m = part_mask(p.image(), &spec).unwrap();
        let before = p.image().to_rgba8();
        apply_part(&mut p, &bright(), &m).unwrap();
        let after = p.image().to_rgba8();
        assert_eq!(after.get_pixel(2, 5)[0], before.get_pixel(2, 5)[0]);
        assert!(after.get_pixel(18, 5)[0] > before.get_pixel(18, 5)[0]);
    }

    #[test]
    fn two_parts_over_each_other_apply_in_order() {
        let mut p = test_pic(20, 10, [100, 100, 100, 255]);
        let mut s1 = part(ff_core::PartKind::Brush);
        s1.strokes = vec![ff_core::MaskStroke {
            keep: true,
            width: 1.0,
            points: vec![ff_core::Point { x: 0.0, y: 0.5 }, ff_core::Point { x: 1.0, y: 0.5 }],
        }];
        let m1 = part_mask(p.image(), &s1).unwrap();
        apply_part(&mut p, &bright(), &m1).unwrap();
        let mid = p.image().to_rgba8().get_pixel(10, 5)[0];
        let dark = ff_core::Adjust {
            brightness: -100.0,
            ..Default::default()
        };
        let m2 = part_mask(p.image(), &s1).unwrap();
        apply_part(&mut p, &dark, &m2).unwrap();
        let end = p.image().to_rgba8().get_pixel(10, 5)[0];
        assert!(mid > 100);
        assert!(end < mid);
    }

    #[test]
    fn turned_and_cropped_pictures_keep_outside_pixels() {
        let mut p = test_pic(40, 30, [100, 100, 100, 255]);
        crate::geometry::crop(&mut p, 5, 5, 20, 20).unwrap();
        crate::geometry::rotate(&mut p, 90.0, None).unwrap();
        let before = p.image().to_rgba8();
        let mut spec = part(ff_core::PartKind::Brush);
        spec.strokes = vec![ff_core::MaskStroke {
            keep: true,
            width: 0.2,
            points: vec![ff_core::Point { x: 0.05, y: 0.05 }, ff_core::Point { x: 0.15, y: 0.15 }],
        }];
        let m = part_mask(p.image(), &spec).unwrap();
        apply_part(&mut p, &bright(), &m).unwrap();
        let after = p.image().to_rgba8();
        assert_eq!(before.get_pixel(19, 19), after.get_pixel(19, 19));
    }
}
