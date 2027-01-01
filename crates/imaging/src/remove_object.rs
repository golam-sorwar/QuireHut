//! Fills a marked area from nearby pixels.
use crate::{geometry, mask, Picture};
use ff_core::{FfError, Operation, Result};
use image::{GrayImage, Rgba, RgbaImage};

const MAX_POINTS: usize = 200_000;
/// Patch radius (patch is (2*R+1)^2).
const R: i32 = 3;

pub fn apply(pic: &mut Picture, op: &Operation) -> Result<()> {
    let Operation::RemoveObject { strokes, soft } = op else {
        return Err(FfError::invalid("this step removes no object"));
    };
    if !(0.0..=100.0).contains(soft) {
        return Err(FfError::invalid("the edge softness is outside its range"));
    }
    let points: usize = strokes.iter().map(|s| s.points.len()).sum();
    if points > MAX_POINTS {
        return Err(FfError::invalid("too many brush strokes"));
    }
    if pic.frames.len() != 1 {
        return Err(FfError::invalid("choose a picture without animation"));
    }
    geometry::orient(pic)?;
    let (w, h) = (pic.image().width(), pic.image().height());
    let mut hole = GrayImage::from_pixel(w, h, image::Luma([0]));
    mask::paint(&mut hole, strokes)?;
    // Soft edge is a blend band; the filled area follows the painted strokes.
    let alpha = soften(&hole, *soft);
    let Some(bounds) = bounds_of(&alpha) else {
        return Ok(()); // nothing marked
    };
    let (x0, y0, x1, y1) = bounds;
    if x0 == 0 && y0 == 0 && x1 == w && y1 == h && is_full(&alpha) {
        return Err(FfError::invalid("the marked area is too large"));
    }
    let mut img = pic.image().to_rgba8();
    let original = img.clone();
    fill(&mut img, &alpha, x0, y0, x1, y1)?;
    // Keep pixels outside the mask identical.
    for y in 0..h {
        for x in 0..w {
            let a = alpha.get_pixel(x, y)[0] as u32;
            if a == 0 {
                img.put_pixel(x, y, *original.get_pixel(x, y));
            } else if a < 255 {
                let src = original.get_pixel(x, y);
                let dst = img.get_pixel(x, y);
                let p = Rgba(std::array::from_fn(|i| {
                    ((src[i] as u32 * (255 - a) + dst[i] as u32 * a + 127) / 255) as u8
                }));
                img.put_pixel(x, y, p);
            }
        }
    }
    pic.frames[0].image = image::DynamicImage::ImageRgba8(img);
    pic.touched = true;
    pic.warn("invented-detail", "The filled part is made up from its surroundings.");
    Ok(())
}

fn is_full(mask: &GrayImage) -> bool {
    mask.pixels().all(|p| p[0] > 0)
}

fn bounds_of(mask: &GrayImage) -> Option<(u32, u32, u32, u32)> {
    let (w, h) = mask.dimensions();
    let mut x0 = w;
    let mut y0 = h;
    let mut x1 = 0u32;
    let mut y1 = 0u32;
    for y in 0..h {
        for x in 0..w {
            if mask.get_pixel(x, y)[0] > 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    if x1 < x0 {
        None
    } else {
        Some((x0, y0, x1 + 1, y1 + 1))
    }
}

fn soften(mask: &GrayImage, soft: f32) -> GrayImage {
    if soft <= 0.0 {
        return mask.clone();
    }
    let (w, h) = mask.dimensions();
    let r = ((soft / 100.0) * (w.min(h) as f32 * 0.03)).round().max(1.0) as usize;
    let v: Vec<f32> = mask.iter().map(|v| *v as f32 / 255.0).collect();
    let b = mask::blur(&v, w as usize, h as usize, r);
    GrayImage::from_fn(w, h, |x, y| {
        let orig = mask.get_pixel(x, y)[0] as f32 / 255.0;
        let blurred = b[y as usize * w as usize + x as usize].clamp(0.0, 1.0);
        let v = orig.max(blurred);
        image::Luma([(v * 255.0).round() as u8])
    })
}

fn fill(img: &mut RgbaImage, mask: &GrayImage, x0: u32, y0: u32, x1: u32, y1: u32) -> Result<()> {
    let (w, h) = img.dimensions();
    let pad = 32u32.max(((x1 - x0).max(y1 - y0)) / 4);
    let rx0 = x0.saturating_sub(pad);
    let ry0 = y0.saturating_sub(pad);
    let rx1 = (x1 + pad).min(w);
    let ry1 = (y1 + pad).min(h);
    let rw = (rx1 - rx0) as usize;
    let rh = (ry1 - ry0) as usize;
    let mut known = vec![false; rw * rh];
    let mut px = vec![[0u8; 4]; rw * rh];
    for y in 0..rh {
        for x in 0..rw {
            let sx = rx0 + x as u32;
            let sy = ry0 + y as u32;
            let i = y * rw + x;
            px[i] = img.get_pixel(sx, sy).0;
            known[i] = mask.get_pixel(sx, sy)[0] == 0;
        }
    }
    if !known.iter().any(|k| *k) {
        return Err(FfError::invalid("the marked area is too large"));
    }

    let mut sum = [0f32; 4];
    let mut count = 0f32;
    for i in 0..px.len() {
        if known[i] {
            for c in 0..4 {
                sum[c] += px[i][c] as f32;
            }
            count += 1.0;
        }
    }
    let avg = if count > 0.0 {
        sum.map(|v| (v / count).round() as u8)
    } else {
        [0, 0, 0, 255]
    };
    let mut filled = px.clone();
    for i in 0..filled.len() {
        if !known[i] {
            filled[i] = avg;
        }
    }

    let mut order = vec![u32::MAX; rw * rh];
    let mut q: std::collections::VecDeque<(usize, usize)> = std::collections::VecDeque::new();
    for y in 0..rh {
        for x in 0..rw {
            let i = y * rw + x;
            if known[i] {
                order[i] = 0;
            } else if neighbours(x, y, rw, rh).any(|(nx, ny)| known[ny * rw + nx]) {
                order[i] = 0;
                q.push_back((x, y));
            }
        }
    }
    while let Some((x, y)) = q.pop_front() {
        let d = order[y * rw + x];
        for (nx, ny) in neighbours(x, y, rw, rh) {
            let ni = ny * rw + nx;
            if order[ni] == u32::MAX {
                order[ni] = d + 1;
                q.push_back((nx, ny));
            }
        }
    }
    let mut holes: Vec<(usize, usize)> = (0..rh)
        .flat_map(|y| (0..rw).map(move |x| (x, y)))
        .filter(|&(x, y)| !known[y * rw + x])
        .collect();
    holes.sort_by_key(|&(x, y)| order[y * rw + x]);

    let mut smooth_known = known.clone();
    let mut smooth = filled.clone();
    for &(x, y) in &holes {
        let mut s = [0f32; 4];
        let mut c = 0f32;
        for rad in 1i32..=6 {
            s = [0.0; 4];
            c = 0.0;
            for dy in -rad..=rad {
                for dx in -rad..=rad {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < rw && (ny as usize) < rh {
                        let ni = ny as usize * rw + nx as usize;
                        if smooth_known[ni] {
                            let wgt = 1.0 / ((dx * dx + dy * dy) as f32).sqrt().max(1.0);
                            for k in 0..4 {
                                s[k] += smooth[ni][k] as f32 * wgt;
                            }
                            c += wgt;
                        }
                    }
                }
            }
            if c > 0.0 {
                break;
            }
        }
        let i = y * rw + x;
        if c > 0.0 {
            smooth[i] = std::array::from_fn(|k| (s[k] / c).round().clamp(0.0, 255.0) as u8);
        }
        smooth_known[i] = true;
    }

    let search = ((rw.max(rh) as i32) / 2).clamp(24, 60);
    let step = if holes.len() > 10_000 {
        4
    } else if holes.len() > 2_000 {
        3
    } else {
        2
    };
    let mut refined = smooth.clone();
    let grid = PatchGrid {
        w: rw as i32,
        h: rh as i32,
        px: &smooth,
        known: &known,
    };
    for &(x, y) in &holes {
        if let Some((bx, by)) = best_patch(&grid, x as i32, y as i32, search, step) {
            refined[y * rw + x] = px[by as usize * rw + bx as usize];
        }
    }
    let mut out = refined.clone();
    for &(x, y) in &holes {
        let mut s = [0f32; 4];
        let mut c = 0f32;
        for (nx, ny) in neighbours(x, y, rw, rh) {
            let ni = ny * rw + nx;
            for k in 0..4 {
                s[k] += refined[ni][k] as f32;
            }
            c += 1.0;
        }
        let i = y * rw + x;
        if c > 0.0 {
            let blur: [u8; 4] = std::array::from_fn(|k| (s[k] / c).round() as u8);
            out[i] = std::array::from_fn(|k| ((refined[i][k] as u16 + blur[k] as u16) / 2) as u8);
        }
    }

    for y in 0..rh {
        for x in 0..rw {
            let sx = rx0 + x as u32;
            let sy = ry0 + y as u32;
            if mask.get_pixel(sx, sy)[0] > 0 {
                img.put_pixel(sx, sy, Rgba(out[y * rw + x]));
            }
        }
    }
    Ok(())
}

fn neighbours(x: usize, y: usize, w: usize, h: usize) -> impl Iterator<Item = (usize, usize)> {
    let (x, y, w, h) = (x as i32, y as i32, w as i32, h as i32);
    [(1, 0), (-1, 0), (0, 1), (0, -1)]
        .into_iter()
        .filter_map(move |(dx, dy)| {
            let nx = x + dx;
            let ny = y + dy;
            (nx >= 0 && ny >= 0 && nx < w && ny < h).then_some((nx as usize, ny as usize))
        })
}

struct PatchGrid<'a> {
    w: i32,
    h: i32,
    px: &'a [[u8; 4]],
    known: &'a [bool],
}

fn best_patch(grid: &PatchGrid<'_>, x: i32, y: i32, search: i32, step: i32) -> Option<(i32, i32)> {
    let (w, h, known) = (grid.w, grid.h, grid.known);
    let mut best: Option<(i64, i32, i32)> = None;
    let mut cy = (y - search).max(R);
    while cy <= (y + search).min(h - 1 - R) {
        let mut cx = (x - search).max(R);
        while cx <= (x + search).min(w - 1 - R) {
            let ci = (cy as usize) * (w as usize) + (cx as usize);
            if known[ci] {
                if let Some(score) = patch_score(grid, x, y, cx, cy) {
                    if best.is_none_or(|b| score < b.0) {
                        best = Some((score, cx, cy));
                    }
                }
            }
            cx += step;
        }
        cy += step;
    }
    if let Some((_, bx, by)) = best {
        let mut best2 = best;
        let mut cy2 = (by - step).max(R);
        while cy2 <= (by + step).min(h - 1 - R) {
            let mut cx2 = (bx - step).max(R);
            while cx2 <= (bx + step).min(w - 1 - R) {
                let ci = (cy2 as usize) * (w as usize) + (cx2 as usize);
                if known[ci] {
                    if let Some(score) = patch_score(grid, x, y, cx2, cy2) {
                        if best2.is_none_or(|b| score < b.0) {
                            best2 = Some((score, cx2, cy2));
                        }
                    }
                }
                cx2 += 1;
            }
            cy2 += 1;
        }
        best = best2;
    }
    best.map(|(_, cx, cy)| (cx, cy))
}

fn patch_score(grid: &PatchGrid<'_>, x: i32, y: i32, cx: i32, cy: i32) -> Option<i64> {
    let (w, h, px, known) = (grid.w, grid.h, grid.px, grid.known);
    let mut s: i64 = 0;
    let mut n: i64 = 0;
    for dy in -R..=R {
        for dx in -R..=R {
            let sy = y + dy;
            let sx = x + dx;
            let ty = cy + dy;
            let tx = cx + dx;
            if sy < 0 || sx < 0 || ty < 0 || tx < 0 || sy >= h || sx >= w || ty >= h || tx >= w {
                continue;
            }
            let si = (sy as usize) * (w as usize) + (sx as usize);
            let ti = (ty as usize) * (w as usize) + (tx as usize);
            if known[si] {
                let a = px[si];
                let b = px[ti];
                let dr = a[0] as i64 - b[0] as i64;
                let dg = a[1] as i64 - b[1] as i64;
                let db = a[2] as i64 - b[2] as i64;
                s += dr * dr + dg * dg + db * db;
                n += 1;
            }
        }
    }
    if n < 3 {
        None
    } else {
        Some(s * 100 / n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Frame, Picture};
    use ff_core::{MaskStroke, MetadataPolicy, Operation, Point};
    use image::{DynamicImage, Rgba, RgbaImage};

    fn pic(w: u32, h: u32, px: [u8; 4]) -> Picture {
        Picture {
            frames: vec![Frame {
                image: DynamicImage::ImageRgba8(RgbaImage::from_pixel(w, h, Rgba(px))),
                delay_ms: 0,
            }],
            icc: None,
            hdr: None,
            exif: None,
            ppi: None,
            source_format: "png".into(),
            orientation: 1,
            plays: 0,
            touched: false,
            policy: MetadataPolicy::Preserve,
            warnings: vec![],
        }
    }

    fn stroke(points: &[(f32, f32)], width: f32) -> MaskStroke {
        MaskStroke {
            keep: true,
            width,
            points: points.iter().map(|&(x, y)| Point { x, y }).collect(),
        }
    }

    #[test]
    fn pixels_outside_the_mask_stay_the_same() {
        let mut p = pic(80, 60, [10, 20, 30, 255]);
        let before = p.image().to_rgba8();
        let op = Operation::RemoveObject {
            strokes: vec![stroke(&[(0.4, 0.4), (0.6, 0.6)], 0.1)],
            soft: 0.0,
        };
        apply(&mut p, &op).unwrap();
        let after = p.image().to_rgba8();
        let mut hole = GrayImage::from_pixel(80, 60, image::Luma([0]));
        mask::paint(
            &mut hole,
            &match &op {
                Operation::RemoveObject { strokes, .. } => strokes.clone(),
                _ => vec![],
            },
        )
        .unwrap();
        for y in 0..60 {
            for x in 0..80 {
                if hole.get_pixel(x, y)[0] == 0 {
                    assert_eq!(
                        before.get_pixel(x, y),
                        after.get_pixel(x, y),
                        "pixel ({x},{y}) changed outside mask"
                    );
                }
            }
        }
        assert!(p.warnings.iter().any(|w| w.code == "invented-detail"));
    }

    #[test]
    fn a_hole_at_the_edge_is_filled() {
        let mut p = Picture {
            frames: vec![Frame {
                image: DynamicImage::ImageRgba8(RgbaImage::from_fn(60, 40, |x, y| {
                    Rgba([x as u8 * 4, y as u8 * 6, 120, 255])
                })),
                delay_ms: 0,
            }],
            icc: None,
            hdr: None,
            exif: None,
            ppi: None,
            source_format: "png".into(),
            orientation: 1,
            plays: 0,
            touched: false,
            policy: MetadataPolicy::Preserve,
            warnings: vec![],
        };
        let before = p.image().to_rgba8();
        let op = Operation::RemoveObject {
            strokes: vec![stroke(&[(0.0, 0.0), (0.1, 0.1)], 0.12)],
            soft: 0.0,
        };
        apply(&mut p, &op).unwrap();
        let after = p.image().to_rgba8();
        let mut hole = GrayImage::from_pixel(60, 40, image::Luma([0]));
        mask::paint(
            &mut hole,
            &match &op {
                Operation::RemoveObject { strokes, .. } => strokes.clone(),
                _ => vec![],
            },
        )
        .unwrap();
        for y in 0..40 {
            for x in 0..60 {
                if hole.get_pixel(x, y)[0] == 0 {
                    assert_eq!(
                        before.get_pixel(x, y),
                        after.get_pixel(x, y),
                        "pixel ({x},{y}) changed outside mask"
                    );
                }
            }
        }
        assert!(p.warnings.iter().any(|w| w.code == "invented-detail"));
    }

    #[test]
    fn a_hole_as_large_as_the_picture_is_refused() {
        let mut p = pic(10, 10, [100, 100, 100, 255]);
        let op = Operation::RemoveObject {
            strokes: vec![stroke(&[(0.0, 0.5), (1.0, 0.5)], 1.0)],
            soft: 0.0,
        };
        let err = apply(&mut p, &op).unwrap_err();
        assert!(err.to_string().contains("too large"), "{err}");
    }
}
