//! AVIF pictures, decoded with the same code on every system.
use crate::{
    bmff::{Container, Property, Track},
    decode::check_budget,
    Frame, Picture,
};
use ff_core::{FfError, Result};
use image::{DynamicImage, GenericImage, ImageBuffer};
use re_rav1d::{
    include::dav1d::{
        data::Dav1dData,
        dav1d::{Dav1dContext, Dav1dSettings},
        headers::{DAV1D_PIXEL_LAYOUT_I400, DAV1D_PIXEL_LAYOUT_I420, DAV1D_PIXEL_LAYOUT_I422},
        picture::Dav1dPicture,
    },
    src::lib::*,
};
use std::ptr::NonNull;

fn broken() -> FfError {
    FfError::damaged("the AVIF picture")
}

/// Brightness and colour planes as numbers of `bits` bits, without padding.
struct Planes {
    w: usize,
    h: usize,
    bits: u32,
    /// Halved across, halved down.
    half: (bool, bool),
    /// One plane for grey pictures, otherwise three.
    p: Vec<Vec<u16>>,
    primaries: u16,
    transfer: u16,
    matrix: u16,
    full: bool,
}

/// Closes the decoder and frees its picture on every way out.
struct Decoder(Option<Dav1dContext>);
impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: the context came from `dav1d_open` and is closed once.
        unsafe { dav1d_close(Some(NonNull::from(&mut self.0))) };
    }
}
struct Held(Dav1dPicture);
impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: a default or filled picture may be released once.
        unsafe { dav1d_picture_unref(Some(NonNull::from(&mut self.0))) };
    }
}

fn opened(limit: u32) -> Result<Decoder> {
    let ok = |r: re_rav1d::Dav1dResult| if r.0 == 0 { Ok(()) } else { Err(broken()) };
    // SAFETY: the calls follow the order the decoder documents, a logger of zeros is the documented way to have
    // none, and the context is released by its guard.
    unsafe {
        let mut s = std::mem::MaybeUninit::<Dav1dSettings>::uninit();
        dav1d_default_settings(NonNull::from(&mut s).cast());
        let mut s = s.assume_init();
        // One thread: a still picture is quick, and a fault in a helper thread would leave this one waiting.
        s.n_threads = 1;
        s.max_frame_delay = 1;
        s.all_layers = 0;
        s.frame_size_limit = limit;
        // A damaged file is reported by the return value; nothing is printed.
        s.logger = std::mem::zeroed();
        let mut d = Decoder(None);
        ok(dav1d_open(Some(NonNull::from(&mut d.0)), Some(NonNull::from(&mut s))))?;
        Ok(d)
    }
}

/// The next picture. Those of an animation are given to the same decoder one after the other.
fn planes(d: &mut Decoder, data: &[u8]) -> Result<Planes> {
    // SAFETY: the calls follow the order the decoder documents. `data` outlives the call that copies it, the
    // picture is released by its guard, and every plane is read within the size, stride and depth the decoder
    // reports for it.
    unsafe {
        let mut input = Dav1dData::default();
        let room = dav1d_data_create(Some(NonNull::from(&mut input)), data.len());
        if room.is_null() {
            return Err(broken());
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), room, data.len());
        let mut pic = Held(Dav1dPicture::default());
        let mut got = false;
        // The whole picture is in one piece, but the decoder may ask to be emptied before it takes everything.
        for _ in 0..64 {
            if input.sz > 0 {
                let r = dav1d_send_data(d.0, Some(NonNull::from(&mut input)));
                if r.0 != 0 && r.0 != -AGAIN {
                    dav1d_data_unref(Some(NonNull::from(&mut input)));
                    return Err(broken());
                }
            }
            let r = dav1d_get_picture(d.0, Some(NonNull::from(&mut pic.0)));
            if r.0 == 0 {
                got = true;
                break;
            }
            if r.0 != -AGAIN || input.sz == 0 {
                break;
            }
        }
        dav1d_data_unref(Some(NonNull::from(&mut input)));
        if !got {
            return Err(broken());
        }
        let p = &pic.0;
        let (w, h) = (p.p.w.max(0) as usize, p.p.h.max(0) as usize);
        let head = p.seq_hdr.ok_or_else(broken)?.as_ref();
        let (grey, half) = match p.p.layout {
            DAV1D_PIXEL_LAYOUT_I400 => (true, (false, false)),
            DAV1D_PIXEL_LAYOUT_I420 => (false, (true, true)),
            DAV1D_PIXEL_LAYOUT_I422 => (false, (true, false)),
            _ => (false, (false, false)),
        };
        let mut out = vec![];
        for i in 0..if grey { 1 } else { 3 } {
            let from = p.data[i].ok_or_else(broken)?.as_ptr().cast::<u8>();
            let stride = p.stride[(i > 0) as usize];
            let (pw, ph) = if i == 0 {
                (w, h)
            } else {
                (w.div_ceil(1 + half.0 as usize), h.div_ceil(1 + half.1 as usize))
            };
            let mut v = Vec::with_capacity(pw * ph);
            for y in 0..ph {
                let row = from.offset(y as isize * stride);
                if p.p.bpc == 8 {
                    v.extend(std::slice::from_raw_parts(row, pw).iter().map(|b| *b as u16));
                } else {
                    v.extend_from_slice(std::slice::from_raw_parts(row.cast::<u16>(), pw));
                }
            }
            out.push(v);
        }
        Ok(Planes {
            w,
            h,
            bits: p.p.bpc.clamp(8, 16) as u32,
            half,
            p: out,
            primaries: head.pri as u16,
            transfer: head.trc as u16,
            matrix: head.mtrx as u16,
            full: head.color_range != 0,
        })
    }
}
/// `EAGAIN`, which the decoder returns negated.
const AGAIN: i32 = if cfg!(target_os = "macos") { 35 } else { 11 };

impl Planes {
    /// Red, green and blue as fractions, for one row.
    fn row(&self, y: usize, out: &mut Vec<[f32; 3]>) {
        out.clear();
        let max = ((1u32 << self.bits) - 1) as f32;
        let step = (1u32 << (self.bits - 8)) as f32;
        let (y0, ys, cs) = if self.full {
            (0.0, 1.0 / max, 1.0 / max)
        } else {
            (16.0 * step, 1.0 / (219.0 * step), 1.0 / (224.0 * step))
        };
        let mid = 128.0 * step;
        let light = &self.p[0][y * self.w..(y + 1) * self.w];
        if self.p.len() < 3 {
            out.extend(light.iter().map(|v| [((*v as f32 - y0) * ys).clamp(0.0, 1.0); 3]));
            return;
        }
        let cw = self.w.div_ceil(1 + self.half.0 as usize);
        let ch = self.h.div_ceil(1 + self.half.1 as usize);
        // Colour between two samples is blended, so edges of colour don't show steps.
        let near = |at: usize, half: bool, n: usize| {
            if !half {
                return (at, at, 0.0);
            }
            let f = (at as f32 - 0.5) / 2.0;
            let a = f.floor();
            (a.max(0.0) as usize, ((a + 1.0) as usize).min(n - 1), f - a)
        };
        let (r0, r1, fy) = near(y, self.half.1, ch);
        let chroma = |p: usize, x: usize| {
            let (c0, c1, fx) = near(x, self.half.0, cw);
            let at = |r: usize, c: usize| self.p[p][r * cw + c] as f32;
            let a = at(r0, c0) * (1.0 - fx) + at(r0, c1) * fx;
            let b = at(r1, c0) * (1.0 - fx) + at(r1, c1) * fx;
            a * (1.0 - fy) + b * fy
        };
        // Weights of red and blue in brightness.
        let (kr, kb) = match self.matrix {
            1 => (0.2126, 0.0722),
            4 => (0.30, 0.11),
            7 => (0.212, 0.087),
            9 | 10 => (0.2627, 0.0593),
            _ => (0.299, 0.114),
        };
        let kg = 1.0 - kr - kb;
        for (x, l) in light.iter().enumerate() {
            let c = |v: f32| v.clamp(0.0, 1.0);
            if self.matrix == 0 {
                // The planes hold green, blue and red themselves.
                let s = |v: f32| c((v - y0) * ys);
                out.push([s(chroma(2, x)), s(*l as f32), s(chroma(1, x))]);
                continue;
            }
            let l = (*l as f32 - y0) * ys;
            let (cb, cr) = ((chroma(1, x) - mid) * cs, (chroma(2, x) - mid) * cs);
            if self.matrix == 8 {
                let t = l - cb;
                out.push([c(t + cr), c(l + cb), c(t - cr)]);
                continue;
            }
            let r = l + 2.0 * (1.0 - kr) * cr;
            let b = l + 2.0 * (1.0 - kb) * cb;
            out.push([c(r), c((l - kr * r - kb * b) / kg), c(b)]);
        }
    }
}

/// One coded picture, or the tiles of a larger one, before turning. Eight bits stay eight bits.
fn whole(c: &Container, id: u32) -> Result<(DynamicImage, Option<[u16; 2]>)> {
    if let Some(g) = c.grid(id)? {
        check_budget(g.width, g.height, 8, 2)?;
        let mut out: Option<DynamicImage> = None;
        let mut colour = None;
        let mut tile = (0, 0);
        for (n, t) in g.tiles.iter().enumerate() {
            if c.grid(*t)?.is_some() {
                return Err(broken());
            }
            let (img, found) = whole(c, *t)?;
            let into = out.get_or_insert_with(|| {
                tile = (img.width(), img.height());
                colour = found;
                match &img {
                    DynamicImage::ImageRgba16(_) => DynamicImage::ImageRgba16(ImageBuffer::new(g.width, g.height)),
                    _ => DynamicImage::ImageRgba8(ImageBuffer::new(g.width, g.height)),
                }
            });
            let (x, y) = (n as u32 % g.columns * tile.0, n as u32 / g.columns * tile.1);
            if (img.width(), img.height()) != tile || x >= g.width || y >= g.height {
                return Err(broken());
            }
            // The last column and row may reach past the picture.
            let part = img.crop_imm(0, 0, tile.0.min(g.width - x), tile.1.min(g.height - y));
            match (into, part) {
                (DynamicImage::ImageRgba8(o), DynamicImage::ImageRgba8(p)) => o.copy_from(&p, x, y),
                (DynamicImage::ImageRgba16(o), DynamicImage::ImageRgba16(p)) => o.copy_from(&p, x, y),
                _ => return Err(broken()),
            }
            .map_err(|_| broken())?;
        }
        return Ok((out.ok_or_else(broken)?, colour));
    }
    if &c.kind(id) != b"av01" {
        return Err(FfError::unsupported("this kind of AVIF picture"));
    }
    let (w, h) = c.size(id).ok_or_else(broken)?;
    check_budget(w, h, 8, 3)?;
    let mut p = planes(&mut opened(w.saturating_mul(h))?, &c.data(id)?)?;
    if (p.w, p.h) != (w as usize, h as usize) {
        return Err(broken());
    }
    let img = coloured(&mut p, c.properties(id))?;
    Ok((img, Some([p.primaries, p.transfer])))
}

/// Pixels of a decoded picture. What the container says about colour comes before what the picture data says.
fn coloured<'a>(p: &mut Planes, properties: impl Iterator<Item = &'a Property>) -> Result<DynamicImage> {
    for x in properties {
        if let Property::Colour {
            primaries,
            transfer,
            matrix,
            full,
        } = x
        {
            (p.primaries, p.transfer, p.matrix, p.full) = (*primaries, *transfer, *matrix, *full);
        }
    }
    let mut row = Vec::with_capacity(p.w);
    macro_rules! fill {
        ($t:ty, $kind:path) => {{
            let max = <$t>::MAX as f32;
            let mut v: Vec<$t> = Vec::with_capacity(p.w * p.h * 4);
            for y in 0..p.h {
                p.row(y, &mut row);
                for c in &row {
                    v.extend(c.map(|c| (c * max + 0.5) as $t));
                    v.push(<$t>::MAX);
                }
            }
            $kind(ImageBuffer::from_raw(p.w as u32, p.h as u32, v).ok_or_else(broken)?)
        }};
    }
    Ok(if p.bits == 8 {
        fill!(u8, DynamicImage::ImageRgba8)
    } else {
        fill!(u16, DynamicImage::ImageRgba16)
    })
}

/// Puts a picture of the transparency into the pixels it belongs to.
fn see_through(img: &mut DynamicImage, mask: &DynamicImage, over: bool) -> Result<()> {
    if (mask.width(), mask.height()) != (img.width(), img.height()) {
        return Err(broken());
    }
    macro_rules! apply {
        ($i:expr, $m:expr, $t:ty) => {
            for (p, m) in $i.pixels_mut().zip($m.pixels()) {
                p[3] = m[0];
                if over && m[0] != 0 {
                    for c in 0..3 {
                        p[c] = ((p[c] as u64 * <$t>::MAX as u64) / m[0] as u64).min(<$t>::MAX as u64) as $t;
                    }
                }
            }
        };
    }
    match img {
        DynamicImage::ImageRgba8(i) => apply!(i, mask.to_rgba8(), u8),
        DynamicImage::ImageRgba16(i) => apply!(i, mask.to_rgba16(), u16),
        _ => {}
    }
    Ok(())
}

/// Every picture of an animation with its time.
fn animation(c: &Container, t: &Track, alpha: Option<&Track>, pic: &mut Picture) -> Result<[u16; 2]> {
    if &t.kind != b"av01" || alpha.is_some_and(|a| a.parts.len() != t.parts.len() || &a.kind != b"av01") {
        return Err(FfError::unsupported("this kind of AVIF animation"));
    }
    let (w, h) = t.size;
    let limit = w.saturating_mul(h);
    let mut main = opened(limit)?;
    let mut mask = alpha.map(|a| opened(limit).map(|d| (d, a))).transpose()?;
    let mut colour = [2, 2];
    // Chosen once: the track's own transforms, or else those of the primary item.
    let track_turns = t
        .properties
        .iter()
        .any(|p| matches!(p, Property::Clip(_) | Property::Turn(_) | Property::Mirror(_)));
    // Whichever list is used, each geometric transform may appear only once, so a frame gets at
    // most one crop, one turn and one mirror.
    let (mut clips, mut turns, mut mirrors) = (0, 0, 0);
    let chosen: Box<dyn Iterator<Item = &Property>> = if track_turns {
        Box::new(t.properties.iter())
    } else {
        Box::new(c.properties(c.primary))
    };
    for p in chosen {
        let seen = match p {
            Property::Clip(_) => &mut clips,
            Property::Turn(_) => &mut turns,
            Property::Mirror(_) => &mut mirrors,
            _ => continue,
        };
        *seen += 1;
        if *seen > 1 {
            return Err(FfError::damaged("the picture container"));
        }
    }
    for (n, part) in t.parts.iter().enumerate() {
        let each = pic
            .frames
            .first()
            .map_or(8, |f| f.image.color().bytes_per_pixel() as u64);
        check_budget(w, h, each, n as u64 + 2)?;
        let mut p = planes(&mut main, part)?;
        if (p.w, p.h) != (w as usize, h as usize) {
            return Err(broken());
        }
        let mut image = coloured(&mut p, t.properties.iter())?;
        colour = [p.primaries, p.transfer];
        if let Some((d, a)) = &mut mask {
            let mut m = planes(d, a.parts[n])?;
            see_through(&mut image, &coloured(&mut m, a.properties.iter())?, t.premultiplied)?;
        }
        let image = if track_turns {
            crate::bmff::arrange_properties(t.properties.iter(), image)
        } else {
            c.arrange(c.primary, image)
        };
        pic.frames.push(Frame {
            image,
            delay_ms: t.delays_ms[n],
        });
    }
    pic.plays = t.plays();
    Ok(colour)
}

pub fn decode(bytes: &[u8], pic: &mut Picture) -> Result<()> {
    let c = Container::read(bytes)?;
    let id = c.primary;
    let moving = crate::bmff::animation(bytes)?.filter(|(t, _)| t.parts.len() > 1);
    let (colour, still) = if let Some((t, alpha)) = &moving {
        (Some(animation(&c, t, alpha.as_ref(), pic)?), None)
    } else {
        let (mut img, found) = whole(&c, id)?;
        if let Some(a) = c.alpha(id) {
            see_through(&mut img, &whole(&c, a)?.0, c.premultiplied(id))?;
        }
        (found, Some(img))
    };
    let properties = || match &moving {
        Some((t, _)) => t.properties.iter().collect::<Vec<_>>(),
        None => c.properties(id).collect(),
    };
    let colour = properties()
        .into_iter()
        .find_map(|p| match p {
            Property::Colour {
                primaries, transfer, ..
            } => Some([*primaries, *transfer]),
            _ => None,
        })
        .or(colour);
    pic.icc = properties().into_iter().find_map(|p| match p {
        Property::Profile(p) => Some(p.clone()),
        _ => None,
    });
    if let Some([primaries, transfer]) = colour {
        pic.hdr = crate::hdr::of(primaries, transfer);
        if pic.hdr.is_some() {
            pic.icc = None;
        } else if pic.icc.is_none() {
            pic.icc = crate::metadata::named_profile(primaries, transfer);
        }
    }
    pic.exif = c.exif();
    pic.ppi = pic.exif.as_deref().and_then(crate::metadata::exif_ppi);
    if c.gain_map() {
        pic.warn("gain-map-dropped", "");
    }
    if c.pictures() > 1 && still.is_some() {
        pic.warn("primary-image-only", format!("{} pictures in the file", c.pictures()));
    }
    if let Some(img) = still {
        pic.frames.push(Frame {
            // The turn belongs to the container, so nothing is left to do for the orientation in the details.
            image: c.arrange(id, img),
            delay_ms: 0,
        });
    }
    Ok(())
}

/// Red, green and blue as the three planes of the file, in whole steps of 10 bits.
fn ten([r, g, b]: [f32; 3], kr: f32, kb: f32) -> [u16; 3] {
    let y = kr * r + (1.0 - kr - kb) * g + kb * b;
    let at = |v: f32| (v * 1023.0).round().clamp(0.0, 1023.0) as u16;
    let side = |v: f32| (v * 1023.0 + 512.0).round().clamp(0.0, 1023.0) as u16;
    [
        at(y),
        side((b - y) / (2.0 - 2.0 * kb)),
        side((r - y) / (2.0 - 2.0 * kr)),
    ]
}

/// Writes a still picture. 16-bit and HDR inputs keep 10-bit depth; 8-bit inputs use 8-bit depth and faster
/// presets for large photos so encoding finishes quickly within the memory budget.
pub fn encode(img: &DynamicImage, quality: u8, colour: Option<(u16, u16)>, exif: Option<Vec<u8>>) -> Result<Vec<u8>> {
    use avif_serialize::constants as code;
    use rgb::FromSlice;
    let fail = |e: &dyn std::fmt::Display| FfError::damaged(format!("encoder: {e}"));
    let (w, h) = (img.width() as usize, img.height() as usize);
    let pixels = w.saturating_mul(h);
    let deep = matches!(img, DynamicImage::ImageRgba16(_));
    let mut e = ravif::Encoder::new()
        .with_quality(quality as f32)
        .with_alpha_quality(100.0)
        .with_speed(speed_for(pixels));
    if !deep {
        e = e.with_bit_depth(ravif::BitDepth::Eight);
    }
    if pixels >= 4_000_000 {
        // Bound tile concurrency on large photos so encoder buffers stay well under the memory budget.
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 4));
        e = e.with_num_threads(Some(threads));
    }
    let wide = matches!(colour, Some((9, _)));
    let made = match img {
        DynamicImage::ImageRgba16(i) => {
            let (kr, kb) = if wide { (0.2627, 0.0593) } else { (0.299, 0.114) };
            let planes = i
                .pixels()
                .map(|p| ten([p[0], p[1], p[2]].map(|v| v as f32 / u16::MAX as f32), kr, kb));
            let alpha = i.pixels().any(|p| p[3] != u16::MAX).then(|| {
                i.pixels()
                    .map(|p| ((p[3] as u32 * 1023 + u16::MAX as u32 / 2) / u16::MAX as u32) as u16)
            });
            let m = if wide {
                ravif::MatrixCoefficients::BT2020NCL
            } else {
                ravif::MatrixCoefficients::BT601
            };
            e.encode_raw_planes_10_bit(w, h, planes, alpha, ravif::PixelRange::Full, m)
        }
        DynamicImage::ImageRgb8(i) => e.encode_rgb(ravif::Img::new(i.as_raw().as_rgb(), w, h)),
        DynamicImage::ImageRgba8(i) => e.encode_rgba(ravif::Img::new(i.as_raw().as_rgba(), w, h)),
        i => {
            let px = i.to_rgba8();
            e.encode_rgba(ravif::Img::new(px.as_raw().as_rgba(), w, h))
        }
    }
    .map_err(|e| fail(&e))?
    .avif_file;
    if colour.is_none() && exif.is_none() {
        return Ok(made);
    }
    // The encoder calls everything sRGB, so the same picture data gets a container that tells the truth.
    let c = Container::read(&made)?;
    let mut data = c.data(c.primary)?;
    let alpha = c.alpha(c.primary).map(|a| c.data(a)).transpose()?;
    let mut out = avif_serialize::Aviffy::new();
    if let Some((primaries, transfer)) = colour {
        let matrix = if wide && deep { 9 } else { 6 };
        rename(&mut data, matrix, primaries as u8, transfer as u8);
        out.set_color_primaries(match primaries {
            9 => code::ColorPrimaries::Bt2020,
            12 => code::ColorPrimaries::DisplayP3,
            1 => code::ColorPrimaries::Bt709,
            _ => return Err(FfError::unsupported("these colours in AVIF")),
        })
        .set_transfer_characteristics(match transfer {
            13 => code::TransferCharacteristics::Srgb,
            14 => code::TransferCharacteristics::Bt2020_10,
            16 => code::TransferCharacteristics::Smpte2084,
            18 => code::TransferCharacteristics::Hlg,
            _ => return Err(FfError::unsupported("these colours in AVIF")),
        });
        if matrix == 9 {
            out.set_matrix_coefficients(code::MatrixCoefficients::Bt2020Ncl);
        }
    }
    if let Some(e) = exif {
        out.set_exif(e);
    }
    Ok(out.to_vec(&data, alpha.as_deref(), w as u32, h as u32, if deep { 10 } else { 8 }))
}

/// Picture data names its colours too, next to each other and at any bit: primaries, transfer, matrix. Readers that
/// look there instead of into the container have to find the same.
fn rename(data: &mut [u8], matrix: u8, primaries: u8, transfer: u8) {
    let bits =
        |d: &[u8], at: usize| (0..25).fold(0u32, |v, i| v << 1 | (d[(at + i) / 8] >> (7 - (at + i) % 8) & 1) as u32);
    let word = |p: u8, t: u8| 1 << 24 | (p as u32) << 16 | (t as u32) << 8 | matrix as u32;
    let end = (data.len() * 8).min(400).saturating_sub(25);
    let Some(at) = (0..end).find(|at| bits(data, *at) == word(1, 13)) else {
        return;
    };
    for i in 0..25 {
        let (byte, bit) = ((at + i) / 8, 7 - (at + i) % 8);
        let v = (word(primaries, transfer) >> (24 - i) & 1) as u8;
        data[byte] = data[byte] & !(1 << bit) | v << bit;
    }
}

/// Chooses encoder speed by pixel count so large photos finish quickly without growing noticeably.
fn speed_for(pixels: usize) -> u8 {
    if pixels >= 4_000_000 {
        9
    } else if pixels >= 1_000_000 {
        8
    } else {
        6
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare;

    #[test]
    fn large_photos_choose_faster_speed_steps() {
        assert_eq!(speed_for(640 * 480), 6);
        assert_eq!(speed_for(1600 * 1200), 8);
        assert_eq!(speed_for(4000 * 3000), 9);
    }

    #[test]
    fn eight_bit_rgb_encodes_cleanly_with_exif_and_low_pixel_difference() {
        let rgb = ImageBuffer::from_fn(256, 192, |x, y| image::Rgb([(x as u8), (y as u8), ((x + y) / 2) as u8]));
        let img = DynamicImage::ImageRgb8(rgb);
        let exif = b"MM\0*\0\0\0\x08\0\0\0\0\0\0".to_vec();
        let bytes = encode(&img, 85, Some((1, 13)), Some(exif.clone())).unwrap();
        let decoded = crate::decode::decode(&bytes, None).unwrap();
        assert_eq!(decoded.size(), (256, 192));
        assert_eq!(decoded.exif.as_deref(), Some(exif.as_slice()));
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let orig = crate::decode::decode(png.get_ref(), None).unwrap();
        let diff = compare::pictures(orig, decoded).unwrap();
        assert!(diff.mean < 3.0, "unexpected AVIF colour shift: {}", diff.mean);
    }

    #[test]
    fn eight_bit_and_sixteen_bit_inputs_write_matching_avif_depths() {
        let rgb8 = DynamicImage::ImageRgb8(ImageBuffer::from_fn(64, 48, |x, y| {
            image::Rgb([(x * 4) as u8, (y * 5) as u8, ((x + y) * 2) as u8])
        }));
        let rgba8 = DynamicImage::ImageRgba8(ImageBuffer::from_fn(64, 48, |x, y| {
            image::Rgba([(x * 4) as u8, (y * 5) as u8, 120, 255])
        }));
        let rgba16 = DynamicImage::ImageRgba16(ImageBuffer::from_fn(64, 48, |x, y| {
            image::Rgba([(x * 1024) as u16, (y * 1365) as u16, 32_768, u16::MAX])
        }));
        let exif = b"MM\0*\0\0\0\x08\0\0\0\0\0\0".to_vec();

        for (label, img, colour, meta, want_depth, want_bpp) in [
            ("rgb8-plain", &rgb8, None, None, 8u8, 4u8),
            ("rgb8-remux", &rgb8, Some((1, 13)), Some(exif.clone()), 8, 4),
            ("rgba8-plain", &rgba8, None, None, 8, 4),
            ("rgba8-remux", &rgba8, Some((12, 13)), Some(exif.clone()), 8, 4),
            ("rgba16-plain", &rgba16, None, None, 10, 8),
            ("rgba16-remux", &rgba16, Some((12, 13)), Some(exif.clone()), 10, 8),
            ("rgba16-hdr", &rgba16, Some((9, 16)), None, 10, 8),
        ] {
            let bytes = encode(img, 85, colour, meta).unwrap();
            let c = Container::read(&bytes).unwrap();
            assert_eq!(c.depth(c.primary), want_depth, "{label} container depth");
            let decoded = crate::decode::decode(&bytes, None).unwrap();
            assert_eq!(decoded.size(), (64, 48), "{label} size");
            assert_eq!(
                decoded.frames[0].image.color().bytes_per_pixel(),
                want_bpp,
                "{label} decoded bytes_per_pixel"
            );
        }
    }

    #[test]
    fn avif_round_trip_preserves_alpha_in_eight_and_ten_bit_outputs() {
        let rgba8 = DynamicImage::ImageRgba8(ImageBuffer::from_fn(64, 48, |x, y| {
            let a = if y < 16 {
                0
            } else if y < 32 {
                128
            } else {
                255
            };
            image::Rgba([220, if x < 32 { 40 } else { 180 }, 60, a])
        }));
        let exif = b"MM\0*\0\0\0\x08\0\0\0\0\0\0".to_vec();
        for (label, colour, meta) in [
            ("8bit-plain", None, None),
            ("8bit-remux", Some((1, 13)), Some(exif.clone())),
        ] {
            let bytes = encode(&rgba8, 90, colour, meta).unwrap();
            let c = Container::read(&bytes).unwrap();
            assert_eq!(c.depth(c.primary), 8, "{label}");
            assert!(c.alpha(c.primary).is_some(), "{label} missing alpha item");
            let decoded = crate::decode::decode(&bytes, None).unwrap();
            assert!(decoded.has_alpha(), "{label} decoded alpha");
            let px = decoded.frames[0].image.to_rgba8();
            assert!(px.get_pixel(16, 8)[3] < 8, "{label} transparent");
            assert!(px.get_pixel(16, 24)[3].abs_diff(128) < 10, "{label} semi-transparent");
            assert!(px.get_pixel(16, 40)[3] > 247, "{label} opaque");
        }

        let rgba16 = DynamicImage::ImageRgba16(ImageBuffer::from_fn(64, 48, |x, y| {
            let a = if y < 16 {
                0
            } else if y < 32 {
                32_768
            } else {
                u16::MAX
            };
            image::Rgba([56_000, if x < 32 { 10_000 } else { 46_000 }, 15_000, a])
        }));
        for (label, colour, meta) in [("10bit-plain", None, None), ("10bit-remux", Some((12, 13)), Some(exif))] {
            let bytes = encode(&rgba16, 90, colour, meta).unwrap();
            let c = Container::read(&bytes).unwrap();
            assert_eq!(c.depth(c.primary), 10, "{label}");
            assert!(c.alpha(c.primary).is_some(), "{label} missing alpha item");
            let decoded = crate::decode::decode(&bytes, None).unwrap();
            assert!(decoded.has_alpha(), "{label} decoded alpha");
            let DynamicImage::ImageRgba16(px) = &decoded.frames[0].image else {
                panic!("{label} expected ImageRgba16");
            };
            assert!(px.get_pixel(16, 8)[3] < 1024, "{label} transparent");
            assert!(
                px.get_pixel(16, 24)[3].abs_diff(32_768) < 2048,
                "{label} semi-transparent"
            );
            assert!(px.get_pixel(16, 40)[3] > 64_500, "{label} opaque");
        }
    }
}
