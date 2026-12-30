//! Picture marks and frames: highlights, step badges, callouts, spotlights, magnification, and frames.
use crate::{decode::check_budget, geometry, mask, overlay, Picture};
use ff_core::{FfError, Filter, FrameBackground, Operation, Point, ResizeMode, Result, ShapeKind};
use image::{DynamicImage, ImageBuffer, Rgba};

const MOST_POINTS: usize = 20_000;
const MAX_TEXT_BYTES: usize = 2_000;
const MAX_SIDE: u32 = 16_384;
const MOST_FRAME_INPUT: usize = 64;
const FONT_STACK: &str = "Liberation Sans, Noto Sans Bengali, Arial, sans-serif";
const HIGHLIGHT_ALPHA: f32 = 0.38;
const SPOTLIGHT_ALPHA: f32 = 0.55;
const SHADOW_OPACITY: f32 = 0.38;

struct ShapeArgs<'a> {
    points: &'a [Point],
    colour: [u8; 4],
    fill: Option<[u8; 4]>,
    width: f32,
    opacity: f32,
    text: Option<&'a str>,
}

fn rgb(c: [u8; 4]) -> String {
    format!("rgb({},{},{})", c[0], c[1], c[2])
}

fn alpha(c: [u8; 4], opacity: f32) -> f32 {
    (c[3] as f32 / 255.0 * opacity).clamp(0.0, 1.0)
}

fn relative_luminance(c: [u8; 4]) -> f32 {
    let lin = |v: u8| {
        let s = v as f32 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

fn contrast_text(bg: [u8; 4]) -> &'static str {
    // 0.179 is the luminance crossover where white and black share equal contrast.
    if relative_luminance(bg) > 0.179 {
        "#111827"
    } else {
        "#ffffff"
    }
}

fn validate_text(kind: ShapeKind, text: Option<&str>) -> Result<()> {
    let Some(t) = text else {
        return Ok(());
    };
    if !matches!(kind, ShapeKind::Step | ShapeKind::Callout) {
        return Err(FfError::invalid("only steps and callouts take text"));
    }
    if t.len() > MAX_TEXT_BYTES {
        return Err(FfError::invalid("the text is too long"));
    }
    if t.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t')) {
        return Err(FfError::invalid("the text has unsupported control characters"));
    }
    Ok(())
}

/// Draws a highlight, step badge, callout, spotlight, or magnifier mark onto the picture.
pub fn shape(pic: &mut Picture, op: &Operation) -> Result<()> {
    let Operation::ShapeOverlay {
        kind,
        points,
        colour,
        width,
        fill,
        opacity,
        text,
    } = op
    else {
        return Err(FfError::invalid("not a shape"));
    };
    let (w, h) = pic.size();
    if w == 0 || h == 0 {
        return Err(FfError::invalid("the picture has no size"));
    }
    if !(2..=MOST_POINTS).contains(&points.len()) || points.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
        return Err(FfError::invalid("a shape needs at least two valid points"));
    }
    if !width.is_finite() || !(0.0..=0.5).contains(width) {
        return Err(FfError::invalid("the line width is out of range"));
    }
    if !opacity.is_finite() || !(0.0..=1.0).contains(opacity) {
        return Err(FfError::invalid("the opacity is out of range"));
    }
    validate_text(*kind, text.as_deref())?;
    let args = ShapeArgs {
        points,
        colour: geometry::colour(colour)?,
        fill: fill.as_deref().map(geometry::colour).transpose()?,
        width: *width,
        opacity: *opacity,
        text: text.as_deref(),
    };
    match kind {
        ShapeKind::Highlight => highlight(pic, &args),
        ShapeKind::Step => step(pic, &args),
        ShapeKind::Callout => callout(pic, &args),
        ShapeKind::Spotlight => spotlight(pic, &args),
        ShapeKind::Magnify => magnify(pic, &args),
        _ => Err(FfError::invalid("this shape is drawn by another path")),
    }
}

fn highlight(pic: &mut Picture, args: &ShapeArgs<'_>) -> Result<()> {
    let (w, h) = pic.size();
    let short = w.min(h) as f32;
    let pts: Vec<(f32, f32)> = args.points.iter().map(|p| (p.x * w as f32, p.y * h as f32)).collect();
    let base = args.fill.unwrap_or(args.colour);
    // Keep underlying text readable even when the caller asks for full opacity.
    let a = alpha(base, args.opacity * HIGHLIGHT_ALPHA);
    if a <= 0.0 {
        return Ok(());
    }
    let band = if args.width > 0.0 {
        (args.width * short).max(1.0)
    } else {
        (short * 0.04).max(1.0)
    };
    let body = if pts.len() == 2 {
        let ((x0, y0), (x1, y1)) = (pts[0], pts[1]);
        let (mut l, mut t) = (x0.min(x1), y0.min(y1));
        let (mut bw, mut bh) = ((x1 - x0).abs(), (y1 - y0).abs());
        if bh < band && bw >= bh {
            let cy = (y0 + y1) / 2.0;
            bh = band;
            t = cy - band / 2.0;
        } else if bw < band && bh > bw {
            let cx = (x0 + x1) / 2.0;
            bw = band;
            l = cx - band / 2.0;
        } else if bw < band && bh < band {
            let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            bw = band;
            bh = band;
            l = cx - band / 2.0;
            t = cy - band / 2.0;
        }
        format!(
            r#"<rect x="{l}" y="{t}" width="{bw}" height="{bh}" fill="{}" fill-opacity="{a}"/>"#,
            rgb(base)
        )
    } else {
        let d: String = pts
            .iter()
            .enumerate()
            .map(|(i, p)| format!("{}{} {}", if i == 0 { "M" } else { "L" }, p.0, p.1))
            .collect();
        format!(
            r#"<path d="{d}" fill="none" stroke="{}" stroke-width="{band}" stroke-opacity="{a}" stroke-linecap="square" stroke-linejoin="round"/>"#,
            rgb(base)
        )
    };
    let layer = overlay::drawn(&body, w, h)?;
    overlay::lay(pic, layer)
}

fn step(pic: &mut Picture, args: &ShapeArgs<'_>) -> Result<()> {
    let (w, h) = pic.size();
    let short = w.min(h) as f32;
    let (cx, cy) = (args.points[0].x * w as f32, args.points[0].y * h as f32);
    let (x1, y1) = (args.points[1].x * w as f32, args.points[1].y * h as f32);
    let dist = (x1 - cx).hypot(y1 - cy);
    let raw_r = if args.width > 0.0 {
        args.width * short
    } else if dist > 1.0 {
        dist
    } else {
        short * 0.04
    };
    let min_r = if short >= 24.0 { 10.0 } else { 1.0 };
    let max_r = (short * 0.5).max(min_r);
    let r = raw_r.clamp(min_r, max_r);

    let bg = args.fill.unwrap_or(args.colour);
    let a = alpha(bg, args.opacity);
    if a <= 0.0 {
        return Ok(());
    }
    let label = args.text.map(str::trim).filter(|s| !s.is_empty()).unwrap_or("1");
    let chars = label.chars().count().max(1) as f32;
    let font_px = if chars <= 1.0 {
        r * 1.15
    } else if chars <= 2.0 {
        r * 0.95
    } else {
        (r * 1.7 / chars).max(1.0)
    };
    let ty = cy + font_px * 0.35;
    let stroke_attr = match args.fill {
        Some(f) if f != args.colour => {
            let sw = (r * 0.12).max(1.0);
            format!(r#" stroke="{}" stroke-width="{sw}""#, rgb(args.colour))
        }
        _ => String::new(),
    };
    let body = format!(
        r#"<g opacity="{a}"><circle cx="{cx}" cy="{cy}" r="{r}" fill="{}"{stroke_attr}/><text x="{cx}" y="{ty}" text-anchor="middle" font-size="{font_px}" font-family="{FONT_STACK}" font-weight="700" fill="{}">{}</text></g>"#,
        rgb(bg),
        contrast_text(bg),
        overlay::escape(label)
    );
    let layer = overlay::drawn(&body, w, h)?;
    overlay::lay(pic, layer)
}

fn callout(pic: &mut Picture, args: &ShapeArgs<'_>) -> Result<()> {
    let (w, h) = pic.size();
    let short = w.min(h) as f32;
    let (fw, fh) = (w as f32, h as f32);
    let tip = (args.points[0].x * fw, args.points[0].y * fh);
    let anchor = (args.points[1].x * fw, args.points[1].y * fh);

    let bg = args.fill.unwrap_or(args.colour);
    let a = alpha(bg, args.opacity);
    if a <= 0.0 {
        return Ok(());
    }

    let raw_text = args.text.unwrap_or("");
    let lines: Vec<String> = if raw_text.trim().is_empty() {
        Vec::new()
    } else {
        raw_text
            .split('\n')
            .map(|l| l.trim_end_matches('\r').replace('\t', "    "))
            .collect()
    };

    let mut font_px = if args.width > 0.0 {
        (args.width * short).max(1.0)
    } else {
        (short * 0.035).clamp(if short >= 48.0 { 12.0 } else { 4.0 }, 72.0)
    };
    let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f32;
    let measure = |fp: f32| {
        let pad_x = fp * 0.85;
        let pad_y = fp * 0.6;
        let line_h = fp * 1.25;
        if lines.is_empty() {
            ((fp * 3.0).max(4.0), (fp * 1.8).max(4.0), pad_y, line_h)
        } else {
            let bw = (max_chars * fp * 0.62 + pad_x * 2.0).max(fp * 2.5);
            let bh = lines.len() as f32 * line_h + pad_y * 2.0;
            (bw, bh, pad_y, line_h)
        }
    };
    let (mut box_w, mut box_h, mut pad_y, mut line_h) = measure(font_px);
    let max_w = (fw * 0.94).max(4.0);
    if box_w > max_w {
        font_px = (font_px * (max_w / box_w)).max(1.0);
        (box_w, box_h, pad_y, line_h) = measure(font_px);
        box_w = box_w.min(max_w);
    }
    let max_h = (fh * 0.94).max(4.0);
    if box_h > max_h {
        font_px = (font_px * (max_h / box_h)).max(1.0);
        (box_w, box_h, pad_y, line_h) = measure(font_px);
        box_w = box_w.min(max_w);
        box_h = box_h.min(max_h);
    }

    let clamp_axis = |center: f32, size: f32, total: f32| {
        if size + 4.0 >= total {
            (total - size) / 2.0
        } else {
            (center - size / 2.0).clamp(2.0, total - size - 2.0)
        }
    };
    let bx = clamp_axis(anchor.0, box_w, fw);
    let mut by = clamp_axis(anchor.1, box_h, fh);
    // Keep the box clear of the pointer tip so the triangle remains visible.
    let tip_inside = tip.0 >= bx && tip.0 <= bx + box_w && tip.1 >= by && tip.1 <= by + box_h;
    if tip_inside && fh > box_h + 12.0 {
        let gap = (font_px * 0.8).max(4.0);
        let shifted = if tip.1 >= fh * 0.5 {
            tip.1 - box_h - gap
        } else {
            tip.1 + gap
        };
        by = shifted.clamp(2.0, fh - box_h - 2.0);
    }

    let (bcx, bcy) = (bx + box_w / 2.0, by + box_h / 2.0);
    let dx = tip.0 - bcx;
    let dy = tip.1 - bcy;
    let dist = dx.hypot(dy);
    let outside = tip.0 < bx || tip.0 > bx + box_w || tip.1 < by || tip.1 > by + box_h;
    let pointer = if dist > 1.0 && outside {
        let hx = (box_w / 2.0).max(0.5);
        let hy = (box_h / 2.0).max(0.5);
        let tx = if dx.abs() > 1e-4 { hx / dx.abs() } else { f32::INFINITY };
        let ty = if dy.abs() > 1e-4 { hy / dy.abs() } else { f32::INFINITY };
        let t_hit = tx.min(ty).clamp(0.0, 1.0);
        let (ex, ey) = (bcx + dx * t_hit, bcy + dy * t_hit);
        let (ux, uy) = (dx / dist, dy / dist);
        let (px, py) = (-uy, ux);
        let inset = (box_w.min(box_h) * 0.25).min(dist * t_hit);
        let (base_cx, base_cy) = (ex - ux * inset, ey - uy * inset);
        let base_half = (box_w.min(box_h) * 0.18).clamp(2.0, (font_px * 0.7).max(2.0));
        Some(format!(
            "{},{} {},{} {},{}",
            tip.0,
            tip.1,
            base_cx + px * base_half,
            base_cy + py * base_half,
            base_cx - px * base_half,
            base_cy - py * base_half
        ))
    } else {
        None
    };

    let rx = (box_h * 0.22).min(font_px * 0.5).max(1.0);
    let fill_rgb = rgb(bg);
    let has_border = args.fill.is_some_and(|f| f != args.colour);
    let mut body = format!(r#"<g opacity="{a}">"#);
    if has_border {
        let sw2 = (font_px * 0.12).max(1.0) * 2.0;
        let stroke_rgb = rgb(args.colour);
        if let Some(ref pts) = pointer {
            body.push_str(&format!(
                r#"<polygon points="{pts}" fill="{stroke_rgb}" stroke="{stroke_rgb}" stroke-width="{sw2}" stroke-linejoin="round"/>"#
            ));
        }
        body.push_str(&format!(
            r#"<rect x="{bx}" y="{by}" width="{box_w}" height="{box_h}" rx="{rx}" fill="{stroke_rgb}" stroke="{stroke_rgb}" stroke-width="{sw2}"/>"#
        ));
    }
    if let Some(ref pts) = pointer {
        body.push_str(&format!(r#"<polygon points="{pts}" fill="{fill_rgb}"/>"#));
    }
    body.push_str(&format!(
        r#"<rect x="{bx}" y="{by}" width="{box_w}" height="{box_h}" rx="{rx}" fill="{fill_rgb}"/>"#
    ));
    if !lines.is_empty() {
        let spans: String = lines
            .iter()
            .enumerate()
            .map(|(i, line)| {
                let ly = by + pad_y + line_h * i as f32 + font_px * 0.85;
                format!(r#"<tspan x="{bcx}" y="{ly}">{}</tspan>"#, overlay::escape(line))
            })
            .collect();
        body.push_str(&format!(
            r#"<text text-anchor="middle" font-size="{font_px}" font-family="{FONT_STACK}" font-weight="600" fill="{}">{spans}</text>"#,
            contrast_text(bg)
        ));
    }
    body.push_str("</g>");
    let layer = overlay::drawn(&body, w, h)?;
    overlay::lay(pic, layer)
}

fn spotlight(pic: &mut Picture, args: &ShapeArgs<'_>) -> Result<()> {
    let (w, h) = pic.size();
    let (fw, fh) = (w as f32, h as f32);
    let a = alpha(args.colour, args.opacity * SPOTLIGHT_ALPHA);
    if a <= 0.0 {
        return Ok(());
    }
    let last = args.points[args.points.len() - 1];
    let (x0, y0) = (args.points[0].x * fw, args.points[0].y * fh);
    let (x1, y1) = (last.x * fw, last.y * fh);
    let l = x0.min(x1).round().clamp(0.0, fw);
    let r = x0.max(x1).round().clamp(0.0, fw);
    let t = y0.min(y1).round().clamp(0.0, fh);
    let b = y0.max(y1).round().clamp(0.0, fh);

    let mut d = format!("M0 0 H{w} V{h} H0 Z");
    if r > l && b > t {
        d.push_str(&format!(" M{l} {t} H{r} V{b} H{l} Z"));
    }
    let mut body = format!(
        r#"<path fill-rule="evenodd" d="{d}" fill="{}" fill-opacity="{a}"/>"#,
        rgb(args.colour)
    );
    if args.width > 0.0 && r > l && b > t {
        let sw = (args.width * w.min(h) as f32).max(1.0);
        // Offset outward by half the stroke width so interior hole pixels remain untouched.
        let half = sw / 2.0;
        body.push_str(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="none" stroke="{}" stroke-width="{sw}" stroke-opacity="{}"/>"#,
            l - half,
            t - half,
            (r - l) + sw,
            (b - t) + sw,
            rgb(args.fill.unwrap_or([255, 255, 255, 255])),
            alpha(args.fill.unwrap_or([255, 255, 255, 255]), args.opacity)
        ));
    }
    let layer = overlay::drawn(&body, w, h)?;
    overlay::lay(pic, layer)
}

fn magnify(pic: &mut Picture, args: &ShapeArgs<'_>) -> Result<()> {
    let (w, h) = pic.size();
    let (fw, fh) = (w as f32, h as f32);
    if args.opacity <= 0.0 {
        return Ok(());
    }
    let last = args.points[args.points.len() - 1];
    let (x0, y0) = (args.points[0].x * fw, args.points[0].y * fh);
    let (x1, y1) = (last.x * fw, last.y * fh);
    let (mut raw_l, mut raw_r) = (x0.min(x1), x0.max(x1));
    let (mut raw_t, mut raw_b) = (y0.min(y1), y0.max(y1));
    if raw_r <= 0.0 || raw_l >= fw || raw_b <= 0.0 || raw_t >= fh {
        return Ok(());
    }
    // Expand a single-point selection into a small square centered on that point.
    if (raw_r - raw_l) < 1.0 && (raw_b - raw_t) < 1.0 {
        let half = (w.min(h) as f32 * 0.05).max(1.0);
        raw_l = x0 - half;
        raw_r = x0 + half;
        raw_t = y0 - half;
        raw_b = y0 + half;
    }
    // Absorb IEEE-754 rounding noise such as 0.6_f32 * 100.0 == 60.000004.
    let l = (raw_l + 1e-4).floor().clamp(0.0, fw - 1.0) as u32;
    let t = (raw_t + 1e-4).floor().clamp(0.0, fh - 1.0) as u32;
    let r = (raw_r - 1e-4).ceil().clamp((l + 1) as f32, fw) as u32;
    let b = (raw_b - 1e-4).ceil().clamp((t + 1) as f32, fh) as u32;
    let sel_w = (r - l).max(1);
    let sel_h = (b - t).max(1);

    let (src_x, src_y, src_w, src_h, dst_x, dst_y, dst_w, dst_h) = if sel_w * 2 <= w && sel_h * 2 <= h {
        let dw = (sel_w * 2).min(MAX_SIDE);
        let dh = (sel_h * 2).min(MAX_SIDE);
        let cx = (l + r) as i64 / 2;
        let cy = (t + b) as i64 / 2;
        let dx = (cx - dw as i64 / 2).clamp(0, (w - dw) as i64) as u32;
        let dy = (cy - dh as i64 / 2).clamp(0, (h - dh) as i64) as u32;
        (l, t, sel_w, sel_h, dx, dy, dw, dh)
    } else {
        // When the region is larger than half the image, zoom its center to stay in bounds.
        let sw = (sel_w / 2).max(1);
        let sh = (sel_h / 2).max(1);
        let sx = l + (sel_w - sw) / 2;
        let sy = t + (sel_h - sh) / 2;
        let dw = sel_w.min(w).min(MAX_SIDE);
        let dh = sel_h.min(h).min(MAX_SIDE);
        (sx, sy, sw, sh, l.min(w - dw), t.min(h - dh), dw, dh)
    };
    check_budget(dst_w, dst_h, 8, 2)?;
    let ring = if args.width > 0.0 {
        (args.width * w.min(h) as f32).max(1.0)
    } else {
        (w.min(h) as f32 * 0.008).clamp(1.0, 8.0)
    };
    let ring_a = alpha(args.colour, args.opacity);
    let body = format!(
        r#"<rect x="{dst_x}" y="{dst_y}" width="{dst_w}" height="{dst_h}" fill="none" stroke="{}" stroke-width="{ring}" stroke-opacity="{ring_a}"/>"#,
        rgb(args.colour)
    );
    let border = DynamicImage::ImageRgba8(overlay::drawn(&body, w, h)?);

    pic.map(|i| {
        let mut zoomed = geometry::scale(i, (src_x, src_y, src_w, src_h), dst_w, dst_h, Filter::Bicubic)?;
        if args.opacity < 1.0 {
            scale_alpha(&mut zoomed, args.opacity);
        }
        let mut out = i.clone();
        geometry::over(&mut out, &zoomed, dst_x as i64, dst_y as i64);
        geometry::over(&mut out, &overlay::matched(&border, i), 0, 0);
        Ok(out)
    })
}

fn scale_alpha(img: &mut DynamicImage, factor: f32) {
    let k = factor.clamp(0.0, 1.0);
    match img {
        DynamicImage::ImageRgba8(buf) => {
            for px in buf.pixels_mut() {
                px[3] = (px[3] as f32 * k).round() as u8;
            }
        }
        DynamicImage::ImageRgba16(buf) => {
            for px in buf.pixels_mut() {
                px[3] = (px[3] as f32 * k).round() as u16;
            }
        }
        _ => {}
    }
}

enum ResolvedBg<'a> {
    Solid([u8; 4]),
    Gradient([u8; 4], [u8; 4]),
    Picture(&'a DynamicImage),
}

struct ShadowSpec {
    pad: usize,
    off_y: isize,
    blur_r: usize,
}

/// Puts a picture in a frame with a solid colour or gradient background.
pub fn frame(pic: &mut Picture, op: &Operation) -> Result<()> {
    frame_with(pic, op, None)
}

/// Puts a picture in a frame, using `backdrop` when the frame requests another input image.
pub fn frame_with(pic: &mut Picture, op: &Operation, backdrop: Option<&DynamicImage>) -> Result<()> {
    let Operation::Frame {
        background,
        padding,
        corner,
        shadow,
        shape,
    } = op
    else {
        return Err(FfError::invalid("not a frame"));
    };
    if !padding.is_finite() || !(0.0..=1.0).contains(padding) {
        return Err(FfError::invalid("the frame padding is out of range"));
    }
    if !corner.is_finite() || !(0.0..=0.5).contains(corner) {
        return Err(FfError::invalid("the frame corner radius is out of range"));
    }
    if !matches!(shape, ShapeKind::Rectangle | ShapeKind::Ellipse) {
        return Err(FfError::invalid("the frame shape is not supported"));
    }
    let resolved = match background {
        FrameBackground::Colour(c) => ResolvedBg::Solid(geometry::colour(c)?),
        FrameBackground::Gradient([a, b]) => ResolvedBg::Gradient(geometry::colour(a)?, geometry::colour(b)?),
        FrameBackground::Input(n) => {
            if !(1..=MOST_FRAME_INPUT).contains(n) {
                return Err(FfError::invalid("the background picture number is out of range"));
            }
            let Some(bg) = backdrop else {
                return Err(FfError::unsupported(
                    "a frame with another picture behind it needs that picture",
                ));
            };
            ResolvedBg::Picture(bg)
        }
    };

    let (iw, ih) = pic.size();
    if iw == 0 || ih == 0 {
        return Err(FfError::invalid("the picture has no size"));
    }
    let short = iw.min(ih) as f64;
    let pad_px = (short * *padding as f64).round() as u32;
    let cw = iw
        .checked_add(pad_px.saturating_mul(2))
        .ok_or_else(|| FfError::invalid("the framed picture is too large"))?;
    let ch = ih
        .checked_add(pad_px.saturating_mul(2))
        .ok_or_else(|| FfError::invalid("the framed picture is too large"))?;
    if cw > MAX_SIDE || ch > MAX_SIDE {
        return Err(FfError::invalid("the framed picture is too large"));
    }
    check_budget(cw, ch, 8, 3)?;

    let cover_bg = match resolved {
        ResolvedBg::Picture(bg) => {
            let cover = Operation::Resize {
                width: Some(cw),
                height: Some(ch),
                percent: None,
                longest: None,
                shortest: None,
                mode: ResizeMode::Cover,
                anchor: ff_core::Anchor::Centre,
                focus: None,
                never_upscale: false,
                auto_swap: false,
                background: None,
                filter: Filter::Lanczos,
            };
            let plan = geometry::plan(bg.width(), bg.height(), &cover)?;
            Some(geometry::scale(bg, plan.src, cw, ch, Filter::Lanczos)?)
        }
        _ => None,
    };

    let coverage = shape_mask(iw, ih, *shape, *corner);
    let draw_shadow = *shadow && (pad_px > 0 || *corner > 0.0 || *shape == ShapeKind::Ellipse);
    let blur_r = ((pad_px as f32 * 0.35).max(short as f32 * 0.025))
        .clamp(1.0, 40.0)
        .round() as usize;
    let blur_r = blur_r.min(cw.min(ch) as usize / 2);
    let off_y = ((pad_px as f32 * 0.2).max(1.0))
        .min((blur_r.max(1)) as f32 * 1.5)
        .round() as isize;
    let spec = ShadowSpec {
        pad: pad_px as usize,
        off_y,
        blur_r,
    };

    pic.map(|i| {
        let deep = matches!(i, DynamicImage::ImageRgba16(_));
        let mut canvas = match (&resolved, &cover_bg) {
            (ResolvedBg::Solid(c), _) => solid_bg(cw, ch, *c, deep),
            (ResolvedBg::Gradient(a, b), _) => gradient_bg(cw, ch, *a, *b, deep),
            (ResolvedBg::Picture(_), Some(scaled)) => overlay::matched(scaled, i),
            (ResolvedBg::Picture(_), None) => solid_bg(cw, ch, [0, 0, 0, 0], deep),
        };
        let placed = match &coverage {
            Some(cov) => apply_mask(i, cov),
            None => i.clone(),
        };
        if draw_shadow {
            let sil = silhouette_alpha(&placed);
            apply_shadow(&mut canvas, &sil, iw as usize, ih as usize, &spec);
        }
        geometry::over(&mut canvas, &placed, pad_px as i64, pad_px as i64);
        Ok(canvas)
    })
}

fn solid_bg(cw: u32, ch: u32, c: [u8; 4], deep: bool) -> DynamicImage {
    if deep {
        DynamicImage::ImageRgba16(ImageBuffer::from_pixel(cw, ch, Rgba(c.map(|v| v as u16 * 257))))
    } else {
        DynamicImage::ImageRgba8(ImageBuffer::from_pixel(cw, ch, Rgba(c)))
    }
}

fn gradient_bg(cw: u32, ch: u32, a: [u8; 4], b: [u8; 4], deep: bool) -> DynamicImage {
    let denom = if cw > 1 { (cw - 1) as f64 } else { 1.0 };
    let af = a.map(|v| v as f64 / 255.0);
    let bf = b.map(|v| v as f64 / 255.0);
    // Interpolate premultiplied RGB so fading toward transparency avoids dark fringes.
    let ap = [af[0] * af[3], af[1] * af[3], af[2] * af[3], af[3]];
    let bp = [bf[0] * bf[3], bf[1] * bf[3], bf[2] * bf[3], bf[3]];
    let row: Vec<[f64; 4]> = (0..cw)
        .map(|x| {
            let t = x as f64 / denom;
            let oa = ap[3] + (bp[3] - ap[3]) * t;
            if oa <= 0.0 {
                [0.0; 4]
            } else {
                [
                    ((ap[0] + (bp[0] - ap[0]) * t) / oa).clamp(0.0, 1.0),
                    ((ap[1] + (bp[1] - ap[1]) * t) / oa).clamp(0.0, 1.0),
                    ((ap[2] + (bp[2] - ap[2]) * t) / oa).clamp(0.0, 1.0),
                    oa.clamp(0.0, 1.0),
                ]
            }
        })
        .collect();
    if deep {
        DynamicImage::ImageRgba16(ImageBuffer::from_fn(cw, ch, |x, _| {
            Rgba(row[x as usize].map(|v| (v * 65535.0).round() as u16))
        }))
    } else {
        DynamicImage::ImageRgba8(ImageBuffer::from_fn(cw, ch, |x, _| {
            Rgba(row[x as usize].map(|v| (v * 255.0).round() as u8))
        }))
    }
}

fn shape_mask(w: u32, h: u32, shape: ShapeKind, corner: f32) -> Option<Vec<f32>> {
    if shape == ShapeKind::Ellipse {
        let (rx, ry) = (w as f64 / 2.0, h as f64 / 2.0);
        let mut out = Vec::with_capacity(w as usize * h as usize);
        for y in 0..h {
            let dy = (y as f64 + 0.5 - ry) / ry;
            for x in 0..w {
                let dx = (x as f64 + 0.5 - rx) / rx;
                let d = (dx * dx + dy * dy).sqrt();
                let grad = (dx / rx).hypot(dy / ry).max(1e-6);
                let sd = (d - 1.0) / grad;
                out.push((0.5 - sd).clamp(0.0, 1.0) as f32);
            }
        }
        return Some(out);
    }
    let short = w.min(h) as f64;
    let r = (short * corner as f64).min(w as f64 / 2.0).min(h as f64 / 2.0);
    if r <= 0.0 {
        return None;
    }
    let (hx, hy) = (w as f64 / 2.0, h as f64 / 2.0);
    let mut out = Vec::with_capacity(w as usize * h as usize);
    for y in 0..h {
        let py = (y as f64 + 0.5 - hy).abs() - (hy - r);
        for x in 0..w {
            let px = (x as f64 + 0.5 - hx).abs() - (hx - r);
            let sd = px.max(0.0).hypot(py.max(0.0)) + px.max(py).min(0.0) - r;
            out.push((0.5 - sd).clamp(0.0, 1.0) as f32);
        }
    }
    Some(out)
}

fn apply_mask(img: &DynamicImage, cov: &[f32]) -> DynamicImage {
    let mut out = img.clone();
    match &mut out {
        DynamicImage::ImageRgba8(buf) => {
            for (px, k) in buf.pixels_mut().zip(cov) {
                px[3] = (px[3] as f32 * k).round() as u8;
            }
        }
        DynamicImage::ImageRgba16(buf) => {
            for (px, k) in buf.pixels_mut().zip(cov) {
                px[3] = (px[3] as f32 * k).round() as u16;
            }
        }
        _ => {}
    }
    out
}

fn silhouette_alpha(img: &DynamicImage) -> Vec<f32> {
    match img {
        DynamicImage::ImageRgba8(buf) => buf.pixels().map(|p| p[3] as f32 / 255.0).collect(),
        DynamicImage::ImageRgba16(buf) => buf.pixels().map(|p| p[3] as f32 / 65535.0).collect(),
        _ => vec![1.0; img.width() as usize * img.height() as usize],
    }
}

fn apply_shadow(canvas: &mut DynamicImage, sil: &[f32], sw: usize, sh: usize, spec: &ShadowSpec) {
    let cw = canvas.width() as usize;
    let ch = canvas.height() as usize;
    let mut plane = vec![0.0f32; cw * ch];
    for sy in 0..sh {
        let dy = sy as isize + spec.pad as isize + spec.off_y;
        if dy < 0 || dy >= ch as isize {
            continue;
        }
        let dst_row = dy as usize * cw;
        let src_row = sy * sw;
        for sx in 0..sw {
            let dx = sx + spec.pad;
            if dx < cw {
                plane[dst_row + dx] = sil[src_row + sx];
            }
        }
    }
    if spec.blur_r > 0 {
        for _ in 0..3 {
            plane = mask::blur(&plane, cw, ch, spec.blur_r);
        }
    }
    match canvas {
        DynamicImage::ImageRgba8(img) => {
            for (px, a) in img.pixels_mut().zip(plane) {
                let sa = (a * SHADOW_OPACITY).clamp(0.0, 1.0);
                if sa <= 0.0 {
                    continue;
                }
                let ba = px[3] as f32 / 255.0;
                let out_a = sa + ba * (1.0 - sa);
                let keep = if out_a > 0.0 { ba * (1.0 - sa) / out_a } else { 0.0 };
                px[0] = (px[0] as f32 * keep).round() as u8;
                px[1] = (px[1] as f32 * keep).round() as u8;
                px[2] = (px[2] as f32 * keep).round() as u8;
                px[3] = (out_a * 255.0).round() as u8;
            }
        }
        DynamicImage::ImageRgba16(img) => {
            for (px, a) in img.pixels_mut().zip(plane) {
                let sa = (a * SHADOW_OPACITY).clamp(0.0, 1.0);
                if sa <= 0.0 {
                    continue;
                }
                let ba = px[3] as f32 / 65535.0;
                let out_a = sa + ba * (1.0 - sa);
                let keep = if out_a > 0.0 { ba * (1.0 - sa) / out_a } else { 0.0 };
                px[0] = (px[0] as f32 * keep).round() as u16;
                px[1] = (px[1] as f32 * keep).round() as u16;
                px[2] = (px[2] as f32 * keep).round() as u16;
                px[3] = (out_a * 65535.0).round() as u16;
            }
        }
        _ => {}
    }
}

/// Joins the pictures of a scrolling capture into one.
pub fn join_scroll(_pic: &mut Picture, op: &Operation) -> Result<()> {
    let Operation::JoinScroll { .. } = op else {
        return Err(FfError::invalid("not a scroll capture"));
    };
    Err(FfError::unsupported("joining scroll captures is not supported yet"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Frame;
    use image::RgbaImage;

    fn solid_pic(w: u32, h: u32, c: [u8; 4]) -> Picture {
        Picture {
            frames: vec![Frame {
                image: DynamicImage::ImageRgba8(RgbaImage::from_pixel(w, h, Rgba(c))),
                delay_ms: 0,
            }],
            ..crate::empty("png")
        }
    }

    fn px(pic: &Picture, x: u32, y: u32) -> [u8; 4] {
        pic.image().to_rgba8().get_pixel(x, y).0
    }

    fn pt(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    fn shape_op(
        kind: ShapeKind,
        points: Vec<Point>,
        colour: &str,
        width: f32,
        fill: Option<&str>,
        opacity: f32,
        text: Option<&str>,
    ) -> Operation {
        Operation::ShapeOverlay {
            kind,
            points,
            colour: colour.into(),
            width,
            fill: fill.map(Into::into),
            opacity,
            text: text.map(Into::into),
        }
    }

    #[test]
    fn highlight_keeps_underlying_text_readable_on_white() {
        let mut pic = solid_pic(100, 100, [255, 255, 255, 255]);
        // Draw a dark horizontal line representing text.
        if let DynamicImage::ImageRgba8(buf) = &mut pic.frames[0].image {
            for x in 20..80 {
                buf.put_pixel(x, 50, Rgba([0, 0, 0, 255]));
            }
        }
        let op = shape_op(
            ShapeKind::Highlight,
            vec![pt(0.1, 0.5), pt(0.9, 0.5)],
            "#ffff00",
            0.2,
            None,
            1.0,
            None,
        );
        shape(&mut pic, &op).unwrap();

        let bg_px = px(&pic, 50, 45);
        let text_px = px(&pic, 50, 50);
        let outside = px(&pic, 5, 5);
        // Outside is untouched white.
        assert_eq!(outside, [255, 255, 255, 255]);
        // Background is tinted yellow (blue dropped significantly, red/green remain high).
        assert!(bg_px[0] > 240 && bg_px[1] > 240 && bg_px[2] < 200);
        // Text stays clearly darker than the highlight background (not covered opaquely).
        assert!(text_px[0] < 130 && text_px[1] < 130 && bg_px[0] - text_px[0] > 100);
    }

    #[test]
    fn highlight_polyline_renders_multiple_points() {
        let mut pic = solid_pic(100, 100, [255, 255, 255, 255]);
        let op = shape_op(
            ShapeKind::Highlight,
            vec![pt(0.1, 0.2), pt(0.5, 0.2), pt(0.5, 0.8)],
            "#00ff00",
            0.1,
            None,
            0.9,
            None,
        );
        shape(&mut pic, &op).unwrap();
        let on_path = px(&pic, 50, 50);
        let off_path = px(&pic, 10, 80);
        assert!(on_path[0] < 220 && on_path[1] > 240);
        assert_eq!(off_path, [255, 255, 255, 255]);
    }

    #[test]
    fn step_picks_dark_text_on_light_badge_and_white_text_on_dark_badge() {
        let mut light_pic = solid_pic(120, 120, [128, 128, 128, 255]);
        let light_op = shape_op(
            ShapeKind::Step,
            vec![pt(0.5, 0.5), pt(0.7, 0.5)],
            "#ffffff",
            0.25,
            None,
            1.0,
            Some("1"),
        );
        shape(&mut light_pic, &light_op).unwrap();
        let mut saw_dark_glyph = false;
        for y in 40..80 {
            for x in 40..80 {
                let p = px(&light_pic, x, y);
                if p[0] < 100 && p[1] < 100 && p[2] < 100 {
                    saw_dark_glyph = true;
                }
            }
        }
        assert!(saw_dark_glyph, "light badge should render dark step text");

        let mut dark_pic = solid_pic(120, 120, [128, 128, 128, 255]);
        let dark_op = shape_op(
            ShapeKind::Step,
            vec![pt(0.5, 0.5), pt(0.7, 0.5)],
            "#000000",
            0.25,
            None,
            1.0,
            Some("2"),
        );
        shape(&mut dark_pic, &dark_op).unwrap();
        let mut saw_light_glyph = false;
        for y in 40..80 {
            for x in 40..80 {
                let p = px(&dark_pic, x, y);
                if p[0] > 200 && p[1] > 200 && p[2] > 200 {
                    saw_light_glyph = true;
                }
            }
        }
        assert!(saw_light_glyph, "dark badge should render white step text");
    }

    #[test]
    fn callout_draws_box_pointer_and_escaped_multiline_text() {
        let mut pic = solid_pic(240, 180, [255, 255, 255, 255]);
        let op = shape_op(
            ShapeKind::Callout,
            vec![pt(0.15, 0.2), pt(0.65, 0.6)],
            "#1e3a8a",
            0.0,
            None,
            1.0,
            Some("A & B\n<ok> \"hi\""),
        );
        shape(&mut pic, &op).unwrap();
        let box_hit = (120..200)
            .flat_map(|x| (80..140).map(move |y| (x, y)))
            .any(|(x, y)| px(&pic, x, y) != [255, 255, 255, 255]);
        let tip_area_hit = (32..65)
            .flat_map(|x| (32..65).map(move |y| (x, y)))
            .any(|(x, y)| px(&pic, x, y) != [255, 255, 255, 255]);
        assert!(box_hit, "callout box should be drawn");
        assert!(tip_area_hit, "callout pointer tip should reach toward points[0]");
    }

    #[test]
    fn callout_allows_empty_text_without_panicking() {
        let mut pic = solid_pic(120, 120, [255, 255, 255, 255]);
        let op = shape_op(
            ShapeKind::Callout,
            vec![pt(0.1, 0.1), pt(0.6, 0.6)],
            "#ff0000",
            0.0,
            None,
            1.0,
            Some(""),
        );
        shape(&mut pic, &op).unwrap();
        assert!(pic.touched);
    }

    #[test]
    fn spotlight_leaves_hole_unchanged_and_darkens_outside() {
        let mut pic = solid_pic(100, 100, [200, 200, 200, 255]);
        let op = shape_op(
            ShapeKind::Spotlight,
            vec![pt(0.25, 0.25), pt(0.75, 0.75)],
            "#000000",
            0.0,
            None,
            1.0,
            None,
        );
        shape(&mut pic, &op).unwrap();
        assert_eq!(px(&pic, 50, 50), [200, 200, 200, 255]);
        assert_eq!(px(&pic, 26, 26), [200, 200, 200, 255]);
        assert!(px(&pic, 5, 5)[0] < 110);
        assert!(px(&pic, 95, 95)[0] < 110);
    }

    #[test]
    fn magnify_upscales_region_and_draws_border_ring() {
        let mut img = RgbaImage::from_pixel(100, 100, Rgba([255, 255, 255, 255]));
        // Put a red block in the upper-left part of the selected region.
        for y in 40..50 {
            for x in 40..50 {
                img.put_pixel(x, y, Rgba([255, 0, 0, 255]));
            }
        }
        let mut pic = Picture {
            frames: vec![Frame {
                image: DynamicImage::ImageRgba8(img),
                delay_ms: 0,
            }],
            ..crate::empty("png")
        };
        let op = shape_op(
            ShapeKind::Magnify,
            vec![pt(0.4, 0.4), pt(0.6, 0.6)],
            "#0000ff",
            0.02,
            None,
            1.0,
            None,
        );
        shape(&mut pic, &op).unwrap();
        // Original 40..50 red block scaled 2x at (30,30)..(70,70) now fills (30..50, 30..50).
        let zoomed = px(&pic, 35, 35);
        assert!(zoomed[0] > 200 && zoomed[1] < 50 && zoomed[2] < 50);
        // Border ring lies along the edge of the magnified box.
        let ring = px(&pic, 30, 50);
        assert!(ring[2] > 200 && ring[0] < 50);
    }

    #[test]
    fn frame_expands_canvas_with_solid_colour_and_never_shrinks_picture() {
        let mut pic = solid_pic(40, 20, [255, 0, 0, 255]);
        let op = Operation::Frame {
            background: FrameBackground::Colour("#00ff00".into()),
            padding: 0.25,
            corner: 0.0,
            shadow: false,
            shape: ShapeKind::Rectangle,
        };
        frame(&mut pic, &op).unwrap();
        // Shorter side is 20; 0.25 * 20 = 5 px on each side -> 50 x 30.
        assert_eq!(pic.size(), (50, 30));
        assert_eq!(px(&pic, 0, 0), [0, 255, 0, 255]);
        assert_eq!(px(&pic, 5, 5), [255, 0, 0, 255]);
        assert_eq!(px(&pic, 44, 24), [255, 0, 0, 255]);
    }

    #[test]
    fn frame_draws_horizontal_gradient_left_to_right() {
        let mut pic = solid_pic(20, 10, [255, 255, 255, 255]);
        let op = Operation::Frame {
            background: FrameBackground::Gradient(["#ff0000".into(), "#0000ff".into()]),
            padding: 0.5,
            corner: 0.0,
            shadow: false,
            shape: ShapeKind::Rectangle,
        };
        frame(&mut pic, &op).unwrap();
        assert_eq!(pic.size(), (30, 20));
        let left = px(&pic, 0, 0);
        let right = px(&pic, 29, 0);
        assert!(left[0] > 240 && left[2] < 15);
        assert!(right[2] > 240 && right[0] < 15);
        let mid = px(&pic, 15, 0);
        assert!(mid[0] > 80 && mid[2] > 80);
    }

    #[test]
    fn frame_rounds_corners_and_casts_soft_shadow() {
        let mut pic = solid_pic(60, 60, [255, 0, 0, 255]);
        let op = Operation::Frame {
            background: FrameBackground::Colour("#ffffff".into()),
            padding: 0.2,
            corner: 0.3,
            shadow: true,
            shape: ShapeKind::Rectangle,
        };
        frame(&mut pic, &op).unwrap();
        assert_eq!(pic.size(), (84, 84));
        // Rounded corner of the placed red picture reveals background/shadow instead of red.
        let corner_px = px(&pic, 12, 12);
        assert!(corner_px[0] == corner_px[1] && corner_px[1] == corner_px[2]);
        // Just below the placed picture, shadow darkens the white background.
        let under = px(&pic, 42, 74);
        assert!(under[0] < 245 && under[0] > 100);
        // Far outer corner stays bright white.
        assert!(px(&pic, 0, 0)[0] > 250);
    }

    #[test]
    fn frame_supports_ellipse_and_preserves_transparent_picture() {
        let mut pic = solid_pic(40, 40, [0, 120, 255, 128]);
        let op = Operation::Frame {
            background: FrameBackground::Colour("#ffffff".into()),
            padding: 0.25,
            corner: 0.0,
            shadow: false,
            shape: ShapeKind::Ellipse,
        };
        frame(&mut pic, &op).unwrap();
        assert_eq!(pic.size(), (60, 60));
        // Corner of the placed square is outside the ellipse, so it shows pure white.
        assert_eq!(px(&pic, 10, 10), [255, 255, 255, 255]);
        // Center blends semi-transparent blue over white.
        let center = px(&pic, 30, 30);
        assert!(center[2] > center[0] && center[0] > 100);
    }

    #[test]
    fn frame_with_accepts_input_backdrop_and_frame_rejects_missing_one() {
        let mut pic = solid_pic(20, 20, [255, 0, 0, 255]);
        let op = Operation::Frame {
            background: FrameBackground::Input(2),
            padding: 0.5,
            corner: 0.0,
            shadow: false,
            shape: ShapeKind::Rectangle,
        };
        assert!(frame(&mut pic, &op).is_err());
        let bg = DynamicImage::ImageRgba8(RgbaImage::from_pixel(40, 40, Rgba([0, 200, 0, 255])));
        frame_with(&mut pic, &op, Some(&bg)).unwrap();
        assert_eq!(pic.size(), (40, 40));
        assert_eq!(px(&pic, 0, 0), [0, 200, 0, 255]);
        assert_eq!(px(&pic, 20, 20), [255, 0, 0, 255]);
    }

    #[test]
    fn marks_and_frame_handle_tiny_pictures_and_out_of_bounds_points() {
        for size in [1u32, 4u32] {
            let mut pic = solid_pic(size, size, [200, 200, 200, 255]);
            for kind in [
                ShapeKind::Highlight,
                ShapeKind::Step,
                ShapeKind::Callout,
                ShapeKind::Spotlight,
                ShapeKind::Magnify,
            ] {
                let text = matches!(kind, ShapeKind::Step | ShapeKind::Callout).then_some("1");
                let op = shape_op(
                    kind,
                    vec![pt(-0.5, -0.5), pt(1.5, 1.5)],
                    "#ff0000",
                    0.1,
                    None,
                    1.0,
                    text,
                );
                shape(&mut pic, &op).unwrap();
            }
            let fop = Operation::Frame {
                background: FrameBackground::Colour("#000000".into()),
                padding: 1.0,
                corner: 0.5,
                shadow: true,
                shape: ShapeKind::Rectangle,
            };
            frame(&mut pic, &fop).unwrap();
            assert_eq!(pic.size(), (size * 3, size * 3));
        }

        // Completely off-canvas magnify is a safe no-op.
        let mut pic = solid_pic(20, 20, [100, 100, 100, 255]);
        let off = shape_op(
            ShapeKind::Magnify,
            vec![pt(-2.0, -2.0), pt(-1.0, -1.0)],
            "#ff0000",
            0.05,
            None,
            1.0,
            None,
        );
        shape(&mut pic, &off).unwrap();
        assert_eq!(px(&pic, 10, 10), [100, 100, 100, 255]);
    }

    #[test]
    fn shape_and_frame_reject_invalid_values() {
        let mut pic = solid_pic(20, 20, [255, 255, 255, 255]);
        assert!(shape(
            &mut pic,
            &shape_op(
                ShapeKind::Highlight,
                vec![pt(0.1, 0.1)],
                "#ff0000",
                0.1,
                None,
                1.0,
                None
            )
        )
        .is_err());
        assert!(shape(
            &mut pic,
            &shape_op(
                ShapeKind::Highlight,
                vec![pt(f32::NAN, 0.1), pt(0.5, 0.5)],
                "#ff0000",
                0.1,
                None,
                1.0,
                None
            )
        )
        .is_err());
        assert!(shape(
            &mut pic,
            &shape_op(
                ShapeKind::Highlight,
                vec![pt(0.1, 0.1), pt(0.5, 0.5)],
                "not-a-colour",
                0.1,
                None,
                1.0,
                None
            )
        )
        .is_err());
        assert!(shape(
            &mut pic,
            &shape_op(
                ShapeKind::Callout,
                vec![pt(0.1, 0.1), pt(0.5, 0.5)],
                "#ff0000",
                0.1,
                None,
                1.0,
                Some("bad\0text")
            )
        )
        .is_err());
        assert!(shape(
            &mut pic,
            &shape_op(
                ShapeKind::Highlight,
                vec![pt(0.1, 0.1), pt(0.5, 0.5)],
                "#ff0000",
                0.1,
                None,
                f32::INFINITY,
                None
            )
        )
        .is_err());
        assert!(frame(
            &mut pic,
            &Operation::Frame {
                background: FrameBackground::Colour("#ffffff".into()),
                padding: -0.1,
                corner: 0.0,
                shadow: false,
                shape: ShapeKind::Rectangle,
            }
        )
        .is_err());
        assert!(frame(
            &mut pic,
            &Operation::Frame {
                background: FrameBackground::Colour("#ffffff".into()),
                padding: 0.1,
                corner: f32::NAN,
                shadow: false,
                shape: ShapeKind::Rectangle,
            }
        )
        .is_err());
        assert!(frame(
            &mut pic,
            &Operation::Frame {
                background: FrameBackground::Gradient(["bad".into(), "#000000".into()]),
                padding: 0.1,
                corner: 0.0,
                shadow: false,
                shape: ShapeKind::Rectangle,
            }
        )
        .is_err());
        assert!(frame(
            &mut pic,
            &Operation::Frame {
                background: FrameBackground::Colour("#ffffff".into()),
                padding: 0.1,
                corner: 0.0,
                shadow: false,
                shape: ShapeKind::Arrow,
            }
        )
        .is_err());
    }
}
