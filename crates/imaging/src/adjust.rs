use crate::{geometry, Picture};
use ff_core::{Adjust, Area, FfError, ObscureMode, Point, Result};
use image::{DynamicImage, GenericImage, GenericImageView, Rgba};
use std::sync::OnceLock;

const PARALLEL_PIXELS: usize = 500_000;

fn thread_limit() -> usize {
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    // ff-jobs/profile.rs bounds(): Auto allows at most (cores/2).clamp(1, 4) tasks.
    let running_tasks = (cores / 2).clamp(1usize, 4);
    (cores / running_tasks).clamp(1, 4)
}

fn thread_pool() -> &'static rayon::ThreadPool {
    static POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();
    POOL.get_or_init(|| {
        let n = thread_limit();
        rayon::ThreadPoolBuilder::new()
            .num_threads(n)
            .build()
            .unwrap_or_else(|_| rayon::ThreadPoolBuilder::new().build().expect("rayon pool"))
    })
}

/// A smooth line through the points that never overshoots them. Points must run from dark to light.
fn curve(points: &[Point]) -> Result<impl Fn(f32) -> f32> {
    let p: Vec<(f32, f32)> = points.iter().map(|p| (p.x, p.y)).collect();
    let inside = |v: f32| (0.0..=1.0).contains(&v);
    if p.len() > 32 || p.iter().any(|p| !inside(p.0) || !inside(p.1)) || p.windows(2).any(|w| w[1].0 - w[0].0 < 1e-4) {
        return Err(FfError::invalid("the points of a curve must run from dark to light"));
    }
    let rise: Vec<f32> = p.windows(2).map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0)).collect();
    // Slopes after Fritsch and Carlson: flat where the direction turns, and never steeper than three times a side.
    let slope: Vec<f32> = (0..p.len())
        .map(|i| match (i.checked_sub(1).and_then(|i| rise.get(i)), rise.get(i)) {
            (Some(a), Some(b)) if a * b <= 0.0 => 0.0,
            (Some(a), Some(b)) => 2.0 * a * b / (a + b),
            (Some(a), None) | (None, Some(a)) => *a,
            _ => 0.0,
        })
        .collect();
    Ok(move |v: f32| {
        let Some(last) = p.last() else { return v };
        if v <= p[0].0 {
            return p[0].1;
        }
        if v >= last.0 {
            return last.1;
        }
        let i = p.partition_point(|q| q.0 <= v) - 1;
        let (a, b) = (p[i], p[i + 1]);
        let w = b.0 - a.0;
        let t = (v - a.0) / w;
        let (t2, t3) = (t * t, t * t * t);
        ((2.0 * t3 - 3.0 * t2 + 1.0) * a.1
            + (t3 - 2.0 * t2 + t) * w * slope[i]
            + (3.0 * t2 - 2.0 * t3) * b.1
            + (t3 - t2) * w * slope[i + 1])
            .clamp(0.0, 1.0)
    })
}

fn channel(a: &Adjust, c: usize) -> Result<impl Fn(f32) -> f32> {
    let whole = curve(&a.curve)?;
    let own = curve([&a.curve_red, &a.curve_green, &a.curve_blue][c])?;
    let gain = 2f32.powf(a.exposure);
    let warm = match c {
        0 => 1.0 + a.temperature / 400.0,
        2 => 1.0 - a.temperature / 400.0,
        _ => 1.0 - a.tint / 400.0,
    };
    let (lo, hi) = (a.black / 255.0, a.white.unwrap_or(255.0) / 255.0);
    let (bright, contrast, gamma) = (a.brightness / 200.0, a.contrast, a.gamma.unwrap_or(1.0));
    let bp = -a.blacks / 400.0;
    let wp = 1.0 - a.whites / 400.0;
    let k = if contrast >= 0.0 {
        1.0 + contrast / 50.0
    } else {
        1.0 + contrast / 100.0
    };
    Ok(move |v: f32| {
        let v = ((v - lo) / (hi - lo).max(1e-3)).clamp(0.0, 1.0).powf(1.0 / gamma);
        let v = ((v - bp) / (wp - bp).max(1e-3)).clamp(0.0, 1.0);
        own(whole(((v * gain * warm + bright - 0.5) * k + 0.5).clamp(0.0, 1.0)))
    })
}

pub fn adjust(pic: &mut Picture, a: &Adjust) -> Result<()> {
    adjust_impl(pic, a, true)
}

/// Tone, colour, blur and sharpen, without the reduce-noise step.
pub fn adjust_without_denoise(pic: &mut Picture, a: &Adjust) -> Result<()> {
    adjust_impl(pic, a, false)
}

/// Reduce noise only.
pub fn denoise_only(pic: &mut Picture, amount: f32) -> Result<()> {
    if !amount.is_finite() || !(0.0..=100.0).contains(&amount) {
        return Err(FfError::invalid("an adjustment is outside its range"));
    }
    if amount <= 0.0 {
        return Ok(());
    }
    pic.map(|img| Ok(denoise(img, amount / 100.0)))
}

fn adjust_impl(pic: &mut Picture, a: &Adjust, run_denoise: bool) -> Result<()> {
    let ranges = [
        (a.exposure, 3.0),
        (a.brightness, 100.0),
        (a.contrast, 100.0),
        (a.saturation, 100.0),
        (a.vibrance, 100.0),
        (a.temperature, 100.0),
        (a.tint, 100.0),
        (a.black, 255.0),
        (a.blur, 100.0),
        (a.sharpen, 100.0),
        (a.denoise, 100.0),
        (a.highlights, 100.0),
        (a.shadows, 100.0),
        (a.whites, 100.0),
        (a.blacks, 100.0),
        (a.clarity, 100.0),
        (a.vignette, 100.0),
        (a.fade, 100.0),
        (a.grain, 100.0),
    ];
    if ranges.iter().any(|(v, m)| !v.is_finite() || v.abs() > *m)
        || !(0.1..=10.0).contains(&a.gamma.unwrap_or(1.0))
        || a.white.unwrap_or(255.0) <= a.black
        || a.black < 0.0
        || a.blur < 0.0
        || a.sharpen < 0.0
        || a.denoise < 0.0
        || a.fade < 0.0
        || a.grain < 0.0
    {
        return Err(FfError::invalid("an adjustment is outside its range"));
    }
    let effective = if run_denoise {
        a.clone()
    } else {
        Adjust {
            denoise: 0.0,
            ..a.clone()
        }
    };
    if effective == Adjust::default() {
        return Ok(());
    }
    let f = [channel(a, 0)?, channel(a, 1)?, channel(a, 2)?];
    let (sat, vib) = (1.0 + a.saturation / 100.0, a.vibrance / 100.0);
    let mix = |p: [f32; 3]| {
        let l = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
        if a.grayscale {
            return [l; 3];
        }
        let spread = p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2]);
        let s = sat * (1.0 + vib * (1.0 - spread));
        p.map(|v| (l + (v - l) * s).clamp(0.0, 1.0))
    };
    let run_denoise = run_denoise && a.denoise > 0.0;
    let has_local = a.highlights != 0.0
        || a.shadows != 0.0
        || a.clarity != 0.0
        || a.vignette != 0.0
        || a.fade != 0.0
        || a.grain != 0.0;
    pic.map(|img| {
        let mut img = img.clone();
        if run_denoise {
            img = denoise(&img, a.denoise / 100.0);
        }
        macro_rules! run {
            ($i:expr, $t:ty, $max:expr) => {{
                let lut: Vec<Vec<f32>> = f
                    .iter()
                    .map(|f| (0..=$max as u32).map(|v| f(v as f32 / $max as f32)).collect())
                    .collect();
                let pixels = ($i.width() as usize) * ($i.height() as usize);
                let row = ($i.width() as usize) * 4;
                let buf: &mut [$t] = $i.as_mut();
                let apply = |chunk: &mut [$t]| {
                    for px in chunk.chunks_exact_mut(4) {
                        let o = mix([
                            lut[0][px[0] as usize],
                            lut[1][px[1] as usize],
                            lut[2][px[2] as usize],
                        ]);
                        for c in 0..3 {
                            px[c] = (o[c] * $max as f32).round() as $t;
                        }
                    }
                };
                if pixels < PARALLEL_PIXELS || thread_limit() <= 1 {
                    apply(buf);
                } else {
                    thread_pool().install(|| {
                        use rayon::prelude::*;
                        buf.par_chunks_mut(row).for_each(apply);
                    });
                }
            }};
        }
        match &mut img {
            DynamicImage::ImageRgba8(i) => run!(i, u8, 255),
            DynamicImage::ImageRgba16(i) => run!(i, u16, 65535),
            _ => {}
        }
        let unit = img.width().max(img.height()) as f32 / 1000.0;
        if has_local {
            img = local_effects(&img, a, unit);
        }
        if a.blur > 0.0 {
            img = img.fast_blur((a.blur / 10.0 * unit).max(0.3));
        }
        if a.sharpen > 0.0 {
            img = unsharp(&img, (0.8 * unit).clamp(0.6, 3.0), a.sharpen / 50.0);
        }
        Ok(img)
    })
}

fn luma_map(img: &DynamicImage) -> (u32, u32, Vec<f32>) {
    let (w, h) = img.dimensions();
    let mut out = Vec::with_capacity((w as usize) * (h as usize));
    match img {
        DynamicImage::ImageRgba8(i) => {
            for p in i.pixels() {
                out.push((0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0);
            }
        }
        DynamicImage::ImageRgba16(i) => {
            for p in i.pixels() {
                out.push((0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 65535.0);
            }
        }
        _ => {
            let rgba = img.to_rgba8();
            for p in rgba.pixels() {
                out.push((0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0);
            }
        }
    }
    (w, h, out)
}

fn blur_luma(w: u32, h: u32, lum: &[f32], sigma: f32) -> Vec<f32> {
    if sigma <= 0.0 || w == 0 || h == 0 {
        return lum.to_vec();
    }
    let mut img = image::GrayImage::new(w, h);
    for (i, p) in img.pixels_mut().enumerate() {
        let v = (lum[i].clamp(0.0, 1.0) * 255.0).round() as u8;
        *p = image::Luma([v]);
    }
    let blurred = DynamicImage::ImageLuma8(img).fast_blur(sigma);
    let g = blurred.to_luma8();
    g.pixels().map(|p| p[0] as f32 / 255.0).collect()
}

fn grain_noise(x: u32, y: u32, size: f32) -> f32 {
    let gx = (x as f32 / size).floor() as u32;
    let gy = (y as f32 / size).floor() as u32;
    let mut n = gx
        .wrapping_mul(374761393)
        .wrapping_add(gy.wrapping_mul(668265263))
        .wrapping_add(2246822519u32);
    n ^= n >> 13;
    n = n.wrapping_mul(1274126177);
    n ^= n >> 16;
    (n as f32 / u32::MAX as f32) * 2.0 - 1.0
}

fn local_effects(img: &DynamicImage, a: &Adjust, unit: f32) -> DynamicImage {
    let (w, h) = img.dimensions();
    let (lw, lh, lum) = luma_map(img);
    debug_assert_eq!((lw, lh), (w, h));
    let mask_blur = (50.0 * unit).max(1.0);
    let clarity_blur = (20.0 * unit).max(1.0);
    let hs_mask = if a.highlights != 0.0 || a.shadows != 0.0 {
        Some(blur_luma(w, h, &lum, mask_blur))
    } else {
        None
    };
    let clarity_base = if a.clarity != 0.0 {
        Some(blur_luma(w, h, &lum, clarity_blur))
    } else {
        None
    };
    let (cx, cy) = ((w as f32 - 1.0) / 2.0, (h as f32 - 1.0) / 2.0);
    let grain_size = (2.0 * unit).max(1.0);
    let fade = (a.fade / 100.0).clamp(0.0, 1.0) * 0.35;
    let grain_amt = (a.grain / 100.0).clamp(0.0, 1.0) * 0.18;
    let vig = a.vignette / 100.0;
    let hi_amt = a.highlights / 100.0;
    let sh_amt = a.shadows / 100.0;
    let cl_amt = a.clarity / 100.0;

    let mut out = img.clone();
    macro_rules! apply {
        ($i:expr, $t:ty, $max:expr) => {{
            let buf: &mut [$t] = $i.as_mut();
            let wusize = w as usize;
            for y in 0..h {
                for x in 0..w {
                    let idx = (y as usize * wusize + x as usize) * 4;
                    let mut r = buf[idx] as f32 / $max;
                    let mut g = buf[idx + 1] as f32 / $max;
                    let mut b = buf[idx + 2] as f32 / $max;
                    let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;

                    if let Some(mask) = &hs_mask {
                        let ml = mask[y as usize * wusize + x as usize];
                        let hw = ml * ml;
                        let sw = (1.0 - ml) * (1.0 - ml);
                        let delta = hi_amt * 0.6 * hw + sh_amt * 0.6 * sw;
                        if delta != 0.0 {
                            let nl = (l + delta).clamp(0.0, 1.0);
                            let scale = if l > 1e-6 {
                                nl / l
                            } else if delta > 0.0 {
                                1.0
                            } else {
                                1.0
                            };
                            if l > 1e-6 {
                                r = (r * scale).clamp(0.0, 1.0);
                                g = (g * scale).clamp(0.0, 1.0);
                                b = (b * scale).clamp(0.0, 1.0);
                            } else {
                                // near-black: lift all channels equally
                                let add = delta.max(0.0);
                                r = (r + add).clamp(0.0, 1.0);
                                g = (g + add).clamp(0.0, 1.0);
                                b = (b + add).clamp(0.0, 1.0);
                            }
                        }
                    }

                    if let Some(base) = &clarity_base {
                        let bl = base[y as usize * wusize + x as usize];
                        let l2 = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                        let detail = l2 - bl;
                        let nl = (l2 + detail * cl_amt * 1.5).clamp(0.0, 1.0);
                        let scale = if l2 > 1e-6 { nl / l2 } else { 1.0 };
                        if l2 > 1e-6 {
                            r = (r * scale).clamp(0.0, 1.0);
                            g = (g * scale).clamp(0.0, 1.0);
                            b = (b * scale).clamp(0.0, 1.0);
                        }
                    }

                    if vig != 0.0 {
                        let nx = if cx > 0.0 { (x as f32 - cx) / cx } else { 0.0 };
                        let ny = if cy > 0.0 { (y as f32 - cy) / cy } else { 0.0 };
                        let d = (nx * nx + ny * ny).min(2.0);
                        let f = (1.0 - vig * d * 0.5).clamp(0.0, 2.0);
                        r = (r * f).clamp(0.0, 1.0);
                        g = (g * f).clamp(0.0, 1.0);
                        b = (b * f).clamp(0.0, 1.0);
                    }

                    if fade > 0.0 {
                        r = fade + r * (1.0 - fade);
                        g = fade + g * (1.0 - fade);
                        b = fade + b * (1.0 - fade);
                    }

                    if grain_amt > 0.0 {
                        let n = grain_noise(x, y, grain_size) * grain_amt;
                        // weight grain toward midtones
                        let l3 = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                        let wgt = 1.0 - (2.0 * l3 - 1.0).abs();
                        let gn = n * (0.5 + 0.5 * wgt);
                        r = (r + gn).clamp(0.0, 1.0);
                        g = (g + gn).clamp(0.0, 1.0);
                        b = (b + gn).clamp(0.0, 1.0);
                    }

                    buf[idx] = (r * $max).round().clamp(0.0, $max) as $t;
                    buf[idx + 1] = (g * $max).round().clamp(0.0, $max) as $t;
                    buf[idx + 2] = (b * $max).round().clamp(0.0, $max) as $t;
                }
            }
        }};
    }
    match &mut out {
        DynamicImage::ImageRgba8(i) => apply!(i, u8, 255.0),
        DynamicImage::ImageRgba16(i) => apply!(i, u16, 65535.0),
        _ => {}
    }
    out
}

fn zip(img: &DynamicImage, other: &DynamicImage, f: impl Fn(f32, f32) -> f32 + Sync + Send) -> DynamicImage {
    let mut out = img.clone();
    let pixels = (img.width() as usize) * (img.height() as usize);
    macro_rules! go {
        ($o:expr, $b:expr, $t:ty, $m:expr) => {{
            let row = ($o.width() as usize) * 4;
            let ob: &mut [$t] = $o.as_mut();
            let bb: &[$t] = $b.as_ref();
            let apply = |(o_chunk, b_chunk): (&mut [$t], &[$t])| {
                for (p, q) in o_chunk.chunks_exact_mut(4).zip(b_chunk.chunks_exact(4)) {
                    for c in 0..3 {
                        p[c] = f(p[c] as f32 / $m, q[c] as f32 / $m).clamp(0.0, 1.0).mul_add($m, 0.5) as $t;
                    }
                }
            };
            if pixels < PARALLEL_PIXELS || thread_limit() <= 1 {
                apply((ob, bb));
            } else {
                thread_pool().install(|| {
                    use rayon::prelude::*;
                    ob.par_chunks_mut(row).zip(bb.par_chunks(row)).for_each(apply);
                });
            }
        }};
    }
    match (&mut out, other) {
        (DynamicImage::ImageRgba8(o), DynamicImage::ImageRgba8(b)) => go!(o, b, u8, 255.0),
        (DynamicImage::ImageRgba16(o), DynamicImage::ImageRgba16(b)) => go!(o, b, u16, 65535.0),
        _ => {}
    }
    out
}
fn unsharp(img: &DynamicImage, sigma: f32, amount: f32) -> DynamicImage {
    zip(img, &img.fast_blur(sigma), |v, b| v + (v - b) * amount)
}
/// Edge-aware smoothing: small deviations from the local mean are treated as noise, larger ones kept.
fn denoise(img: &DynamicImage, amount: f32) -> DynamicImage {
    let t = 0.02 + 0.10 * amount;
    zip(img, &img.fast_blur(1.2 + amount), |v, b| {
        let d = v - b;
        let k = (-(d * d) / (t * t)).exp();
        v - d * k * amount.max(0.3)
    })
}

pub fn obscure(pic: &mut Picture, areas: &[Area], mode: ObscureMode, colour: Option<&str>) -> Result<()> {
    let c = colour.map(geometry::colour).transpose()?.unwrap_or([0, 0, 0, 255]);
    if areas.is_empty() {
        return Err(FfError::invalid("mark at least one area"));
    }
    if mode != ObscureMode::Opaque {
        pic.warn(
            "cosmetic-only",
            "blurred or pixelated content can sometimes be recovered",
        );
    }
    let (w, h) = pic.size();
    let mut boxes = Vec::new();
    for a in areas {
        let (x0, y0) = (
            a.x.floor().clamp(0.0, w as f32) as u32,
            a.y.floor().clamp(0.0, h as f32) as u32,
        );
        let (x1, y1) = (
            a.right().ceil().clamp(0.0, w as f32) as u32,
            a.bottom().ceil().clamp(0.0, h as f32) as u32,
        );
        if x1 <= x0 || y1 <= y0 {
            return Err(FfError::invalid("an area lies outside the image"));
        }
        boxes.push((x0, y0, x1 - x0, y1 - y0));
    }
    pic.map(|img| {
        let mut out = img.clone();
        for &(x, y, bw, bh) in &boxes {
            let part = out.crop_imm(x, y, bw, bh);
            let new = match mode {
                ObscureMode::Opaque => {
                    DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(bw, bh, Rgba([c[0], c[1], c[2], 255])))
                }
                ObscureMode::Blur => part.fast_blur((bw.min(bh) as f32 / 6.0).max(4.0)),
                ObscureMode::Pixelate => {
                    let n = (bw.max(bh) / 8).max(6);
                    part.resize_exact(bw.div_ceil(n), bh.div_ceil(n), image::imageops::Triangle)
                        .resize_exact(bw, bh, image::imageops::Nearest)
                }
            };
            match &mut out {
                DynamicImage::ImageRgba8(o) => o.copy_from(&new.to_rgba8(), x, y),
                DynamicImage::ImageRgba16(o) => o.copy_from(&new.to_rgba16(), x, y),
                _ => Ok(()),
            }
            .map_err(|_| FfError::invalid("an area lies outside the image"))?;
            debug_assert_eq!(out.dimensions(), (w, h));
        }
        Ok(out)
    })
}
