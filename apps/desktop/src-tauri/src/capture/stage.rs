//! Reusable frame compositor for staging captured frames over a gradient background.
//!
//! Pre-renders the background once and reuses its frame buffer across calls so memory
//! stays flat over long exports.

use super::motion::Viewport;
use ff_core::FfError;

pub const MAX_DIMENSION: u32 = 8192;
/// Combined budget for the pre-rendered background and reusable output frame buffers.
pub const MAX_TOTAL_STAGE_BYTES: usize = 256 * 1024 * 1024;
pub const MAX_SOURCE_BYTES: usize = 256 * 1024 * 1024;
pub const MAX_COVERS: usize = 1024;

const BYTES_PER_PIXEL: usize = 4;
// Keeps binary-inexact decimals like 0.29 * 100.0 from drifting onto the neighbour pixel.
const EDGE_EPS: f64 = 1e-9;

#[derive(Debug, Clone, Copy)]
struct Rect {
    x0: usize,
    y0: usize,
    w: usize,
    h: usize,
}

#[derive(Debug, Clone, Copy)]
struct NormRect {
    left: f64,
    top: f64,
    w: f64,
    h: f64,
}

/// Solid redaction rectangle in normalised source coordinates (`0.0..=1.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoverBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub rgb: [u8; 3],
}

/// Output stage layout shared across all frames rendered by a [`StageRenderer`].
#[derive(Debug, Clone, PartialEq)]
pub struct StagePlan {
    pub out_w: u32,
    pub out_h: u32,
    pub bg_top: [u8; 3],
    pub bg_bottom: [u8; 3],
    pub padding: u32,
    pub corner_radius: u32,
    pub covers: Vec<CoverBox>,
}

/// Stateful RGBA compositor that keeps its background and output buffers allocated across frames.
#[derive(Debug, Clone)]
pub struct StageRenderer {
    plan: StagePlan,
    background: Vec<u8>,
    frame_buf: Vec<u8>,
}

impl StageRenderer {
    /// Validates `plan`, pre-renders the vertical gradient background, and allocates the frame buffer once.
    pub fn new(plan: StagePlan) -> Result<Self, FfError> {
        if plan.out_w == 0 || plan.out_h == 0 {
            return Err(FfError::invalid("stage dimensions must be positive"));
        }
        if plan.out_w > MAX_DIMENSION || plan.out_h > MAX_DIMENSION {
            return Err(FfError::invalid("stage dimensions exceed maximum"));
        }
        let frame_bytes = checked_rgba_len(plan.out_w, plan.out_h, MAX_TOTAL_STAGE_BYTES)?;
        let needed_bytes = (frame_bytes as u64).saturating_mul(2);
        let budget_bytes = MAX_TOTAL_STAGE_BYTES as u64;
        if needed_bytes > budget_bytes {
            return Err(FfError::MemoryBudget {
                needed_mib: needed_bytes.div_ceil(1024 * 1024),
                budget_mib: budget_bytes / (1024 * 1024),
            });
        }

        let pad_both = plan
            .padding
            .checked_mul(2)
            .ok_or_else(|| FfError::invalid("stage padding is too large"))?;
        if pad_both >= plan.out_w || pad_both >= plan.out_h {
            return Err(FfError::invalid("stage padding leaves no room for the frame"));
        }

        if plan.covers.len() > MAX_COVERS {
            return Err(FfError::invalid("too many cover boxes"));
        }
        for cover in &plan.covers {
            if !cover.x.is_finite() || !cover.y.is_finite() || !cover.w.is_finite() || !cover.h.is_finite() {
                return Err(FfError::invalid("cover box coordinates must be finite"));
            }
            if cover.w < 0.0 || cover.h < 0.0 {
                return Err(FfError::invalid("cover box size must not be negative"));
            }
        }

        let background = render_gradient(plan.out_w, plan.out_h, plan.bg_top, plan.bg_bottom, frame_bytes);
        let frame_buf = vec![0u8; frame_bytes];

        Ok(Self {
            plan,
            background,
            frame_buf,
        })
    }

    /// Total allocated byte capacity held by the reusable background and output buffers.
    pub fn buffer_capacity(&self) -> usize {
        self.background.capacity().saturating_add(self.frame_buf.capacity())
    }

    /// Composites one RGBA source frame into the stage using `viewport` without reallocating buffers.
    pub fn render_frame(
        &mut self,
        src_w: u32,
        src_h: u32,
        src_rgba: &[u8],
        viewport: Viewport,
    ) -> Result<&[u8], FfError> {
        if src_w == 0 || src_h == 0 {
            return Err(FfError::invalid("source frame dimensions must be positive"));
        }
        if src_w > MAX_DIMENSION || src_h > MAX_DIMENSION {
            return Err(FfError::invalid("source frame dimensions exceed maximum"));
        }
        let expected_src = checked_rgba_len(src_w, src_h, MAX_SOURCE_BYTES)?;
        if src_rgba.len() < expected_src {
            return Err(FfError::invalid("source frame buffer is too short"));
        }

        let vp = clamp_viewport_rect(viewport)?;

        self.frame_buf.copy_from_slice(&self.background);

        let out_w = self.plan.out_w as usize;
        let pad = self.plan.padding as usize;
        let dst = Rect {
            x0: pad,
            y0: pad,
            w: out_w - 2 * pad,
            h: self.plan.out_h as usize - 2 * pad,
        };

        self.blit_viewport(src_w as usize, src_h as usize, src_rgba, vp, out_w, dst);
        self.apply_covers(vp, out_w, dst);
        self.apply_rounded_corners(out_w, dst);

        Ok(&self.frame_buf)
    }

    fn blit_viewport(&mut self, src_w: usize, src_h: usize, src_rgba: &[u8], vp: NormRect, out_w: usize, dst: Rect) {
        let src_w_f = src_w as f64;
        let src_h_f = src_h as f64;
        let dst_w_f = dst.w as f64;
        let dst_h_f = dst.h as f64;
        let max_sx_f = (src_w - 1) as f64;
        let max_sy_f = (src_h - 1) as f64;

        for dy in 0..dst.h {
            let v = (dy as f64 + 0.5) / dst_h_f;
            let sy_norm = vp.top + v * vp.h;
            let sy = (sy_norm * src_h_f).floor().clamp(0.0, max_sy_f) as usize;
            let src_row_start = sy * src_w * BYTES_PER_PIXEL;
            let Some(src_row) = src_rgba.get(src_row_start..src_row_start + src_w * BYTES_PER_PIXEL) else {
                continue;
            };

            let dst_row_start = ((dst.y0 + dy) * out_w + dst.x0) * BYTES_PER_PIXEL;
            let Some(dst_row) = self
                .frame_buf
                .get_mut(dst_row_start..dst_row_start + dst.w * BYTES_PER_PIXEL)
            else {
                continue;
            };

            for (dx, dst_px) in dst_row.as_chunks_mut::<BYTES_PER_PIXEL>().0.iter_mut().enumerate() {
                let u = (dx as f64 + 0.5) / dst_w_f;
                let sx_norm = vp.left + u * vp.w;
                let sx = (sx_norm * src_w_f).floor().clamp(0.0, max_sx_f) as usize;
                let src_off = sx * BYTES_PER_PIXEL;
                if let Some(src_px) = src_row.get(src_off..src_off + BYTES_PER_PIXEL) {
                    dst_px.copy_from_slice(src_px);
                }
            }
        }
    }

    fn apply_covers(&mut self, vp: NormRect, out_w: usize, dst: Rect) {
        let vp_right = vp.left + vp.w;
        let vp_bottom = vp.top + vp.h;
        let dst_w_f = dst.w as f64;
        let dst_h_f = dst.h as f64;

        for cover in &self.plan.covers {
            if cover.w == 0.0 || cover.h == 0.0 {
                continue;
            }
            let c_x0 = cover.x.clamp(0.0, 1.0);
            let c_y0 = cover.y.clamp(0.0, 1.0);
            let c_x1 = (cover.x + cover.w).clamp(c_x0, 1.0);
            let c_y1 = (cover.y + cover.h).clamp(c_y0, 1.0);
            if c_x1 <= c_x0 || c_y1 <= c_y0 {
                continue;
            }
            if c_x1 <= vp.left || c_x0 >= vp_right || c_y1 <= vp.top || c_y0 >= vp_bottom {
                continue;
            }

            let vx0 = ((c_x0 - vp.left) / vp.w).clamp(0.0, 1.0);
            let vx1 = ((c_x1 - vp.left) / vp.w).clamp(0.0, 1.0);
            let vy0 = ((c_y0 - vp.top) / vp.h).clamp(0.0, 1.0);
            let vy1 = ((c_y1 - vp.top) / vp.h).clamp(0.0, 1.0);

            // Round outward so every destination pixel sampling inside the cover is overwritten.
            let px0 = ((vx0 * dst_w_f) + EDGE_EPS).floor().clamp(0.0, dst_w_f) as usize;
            let mut px1 = ((vx1 * dst_w_f) - EDGE_EPS).ceil().clamp(0.0, dst_w_f) as usize;
            let py0 = ((vy0 * dst_h_f) + EDGE_EPS).floor().clamp(0.0, dst_h_f) as usize;
            let mut py1 = ((vy1 * dst_h_f) - EDGE_EPS).ceil().clamp(0.0, dst_h_f) as usize;
            if px1 <= px0 {
                px1 = (px0 + 1).min(dst.w);
            }
            if py1 <= py0 {
                py1 = (py0 + 1).min(dst.h);
            }
            if px1 <= px0 || py1 <= py0 {
                continue;
            }

            let fill = [cover.rgb[0], cover.rgb[1], cover.rgb[2], 255];
            let span_bytes = (px1 - px0) * BYTES_PER_PIXEL;
            for py in py0..py1 {
                let row_start = ((dst.y0 + py) * out_w + dst.x0 + px0) * BYTES_PER_PIXEL;
                if let Some(row) = self.frame_buf.get_mut(row_start..row_start + span_bytes) {
                    for px in row.as_chunks_mut::<BYTES_PER_PIXEL>().0 {
                        px.copy_from_slice(&fill);
                    }
                }
            }
        }
    }

    fn apply_rounded_corners(&mut self, out_w: usize, dst: Rect) {
        let radius = (self.plan.corner_radius as usize).min(dst.w / 2).min(dst.h / 2);
        if radius == 0 {
            return;
        }
        let r_f = radius as f64;
        let r_sq = r_f * r_f;

        for ly in 0..radius {
            let dy = r_f - (ly as f64 + 0.5);
            let dy_sq = dy * dy;
            for lx in 0..radius {
                let dx = r_f - (lx as f64 + 0.5);
                if dx * dx + dy_sq <= r_sq {
                    break;
                }
                let coords = [
                    (dst.x0 + lx, dst.y0 + ly),
                    (dst.x0 + dst.w - 1 - lx, dst.y0 + ly),
                    (dst.x0 + lx, dst.y0 + dst.h - 1 - ly),
                    (dst.x0 + dst.w - 1 - lx, dst.y0 + dst.h - 1 - ly),
                ];
                for (px, py) in coords {
                    let off = (py * out_w + px) * BYTES_PER_PIXEL;
                    if let (Some(dst_px), Some(bg)) = (
                        self.frame_buf.get_mut(off..off + BYTES_PER_PIXEL),
                        self.background.get(off..off + BYTES_PER_PIXEL),
                    ) {
                        dst_px.copy_from_slice(bg);
                    }
                }
            }
        }
    }
}

fn checked_rgba_len(width: u32, height: u32, max_bytes: usize) -> Result<usize, FfError> {
    let bytes = (width as u64)
        .checked_mul(height as u64)
        .and_then(|pixels| pixels.checked_mul(BYTES_PER_PIXEL as u64))
        .ok_or_else(|| FfError::invalid("frame dimensions overflow"))?;
    let limit = max_bytes as u64;
    if bytes > limit {
        return Err(FfError::MemoryBudget {
            needed_mib: bytes.div_ceil(1024 * 1024),
            budget_mib: limit / (1024 * 1024),
        });
    }
    usize::try_from(bytes).map_err(|_| FfError::invalid("frame buffer does not fit in memory"))
}

fn clamp_viewport_rect(viewport: Viewport) -> Result<NormRect, FfError> {
    if !viewport.left.is_finite()
        || !viewport.top.is_finite()
        || !viewport.width.is_finite()
        || !viewport.height.is_finite()
    {
        return Err(FfError::invalid("viewport coordinates must be finite"));
    }
    if viewport.width <= 0.0 || viewport.height <= 0.0 {
        return Err(FfError::invalid("viewport size must be positive"));
    }
    let left = viewport.left.clamp(0.0, 1.0);
    let top = viewport.top.clamp(0.0, 1.0);
    let right = (viewport.left + viewport.width).clamp(left, 1.0);
    let bottom = (viewport.top + viewport.height).clamp(top, 1.0);
    let w = right - left;
    let h = bottom - top;
    if w <= 0.0 || h <= 0.0 {
        return Err(FfError::invalid("viewport is outside the source frame"));
    }
    Ok(NormRect { left, top, w, h })
}

fn render_gradient(out_w: u32, out_h: u32, top: [u8; 3], bottom: [u8; 3], total_bytes: usize) -> Vec<u8> {
    let mut buf = vec![0u8; total_bytes];
    let row_bytes = out_w as usize * BYTES_PER_PIXEL;
    let denom = if out_h > 1 { (out_h - 1) as f64 } else { 1.0 };

    for (y, row) in buf.chunks_exact_mut(row_bytes).enumerate() {
        let t = if out_h > 1 { y as f64 / denom } else { 0.0 };
        let rgba = [
            lerp_u8(top[0], bottom[0], t),
            lerp_u8(top[1], bottom[1], t),
            lerp_u8(top[2], bottom[2], t),
            255,
        ];
        for px in row.as_chunks_mut::<BYTES_PER_PIXEL>().0 {
            px.copy_from_slice(&rgba);
        }
    }
    buf
}

fn lerp_u8(a: u8, b: u8, t: f64) -> u8 {
    let af = a as f64;
    let bf = b as f64;
    (af + (bf - af) * t).round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::motion::clamp_viewport;

    fn pixel_at(buf: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
        let off = (y as usize * width as usize + x as usize) * BYTES_PER_PIXEL;
        [buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]
    }

    fn make_source(width: u32, height: u32, fill: [u8; 4]) -> Vec<u8> {
        let mut buf = vec![0u8; width as usize * height as usize * BYTES_PER_PIXEL];
        for px in buf.as_chunks_mut::<BYTES_PER_PIXEL>().0 {
            px.copy_from_slice(&fill);
        }
        buf
    }

    fn paint_rect(buf: &mut [u8], width: u32, x0: u32, y0: u32, x1: u32, y1: u32, fill: [u8; 4]) {
        for y in y0..y1 {
            for x in x0..x1 {
                let off = (y as usize * width as usize + x as usize) * BYTES_PER_PIXEL;
                buf[off..off + BYTES_PER_PIXEL].copy_from_slice(&fill);
            }
        }
    }

    fn count_rgb(buf: &[u8], target: [u8; 3]) -> usize {
        buf.as_chunks::<BYTES_PER_PIXEL>()
            .0
            .iter()
            .filter(|px| px[0] == target[0] && px[1] == target[1] && px[2] == target[2])
            .count()
    }

    fn base_plan(out_w: u32, out_h: u32, padding: u32, corner_radius: u32, covers: Vec<CoverBox>) -> StagePlan {
        StagePlan {
            out_w,
            out_h,
            bg_top: [20, 40, 200],
            bg_bottom: [220, 80, 40],
            padding,
            corner_radius,
            covers,
        }
    }

    #[test]
    fn background_gradient_matches_plan_outside_padding() {
        let plan = base_plan(120, 100, 10, 0, Vec::new());
        let mut renderer = StageRenderer::new(plan.clone()).expect("valid plan");
        let src = make_source(100, 80, [10, 250, 10, 255]);
        let frame = renderer
            .render_frame(100, 80, &src, clamp_viewport(0.5, 0.5, 1.0))
            .expect("render frame");

        assert_eq!(frame.len(), 120 * 100 * 4);
        assert_eq!(pixel_at(frame, 120, 0, 0), [20, 40, 200, 255]);
        assert_eq!(pixel_at(frame, 120, 119, 0), [20, 40, 200, 255]);
        assert_eq!(pixel_at(frame, 120, 0, 99), [220, 80, 40, 255]);
        assert_eq!(pixel_at(frame, 120, 119, 99), [220, 80, 40, 255]);
        // Inside the padded region the source frame appears intact.
        assert_eq!(pixel_at(frame, 120, 10, 10), [10, 250, 10, 255]);
        assert_eq!(pixel_at(frame, 120, 109, 89), [10, 250, 10, 255]);
        // Left padding at mid-height reflects the vertical midpoint colour.
        let mid_y = 50;
        let t = mid_y as f64 / 99.0;
        assert_eq!(
            pixel_at(frame, 120, 5, mid_y),
            [
                lerp_u8(plan.bg_top[0], plan.bg_bottom[0], t),
                lerp_u8(plan.bg_top[1], plan.bg_bottom[1], t),
                lerp_u8(plan.bg_top[2], plan.bg_bottom[2], t),
                255,
            ]
        );
    }

    #[test]
    fn cover_box_hides_underlying_pixels_when_unzoomed() {
        let secret = [255, 0, 0];
        let cover_rgb = [12, 34, 56];
        let mut src = make_source(100, 100, [200, 200, 200, 255]);
        paint_rect(&mut src, 100, 20, 30, 40, 50, [secret[0], secret[1], secret[2], 255]);

        let cover = CoverBox {
            x: 0.20,
            y: 0.30,
            w: 0.20,
            h: 0.20,
            rgb: cover_rgb,
        };
        let mut renderer = StageRenderer::new(base_plan(120, 120, 10, 0, vec![cover])).expect("valid plan");
        let frame = renderer
            .render_frame(100, 100, &src, clamp_viewport(0.5, 0.5, 1.0))
            .expect("render unzoomed");

        assert_eq!(count_rgb(frame, secret), 0);
        for y in 40..60 {
            for x in 30..50 {
                assert_eq!(pixel_at(frame, 120, x, y), [12, 34, 56, 255]);
            }
        }
        assert_eq!(pixel_at(frame, 120, 29, 40), [200, 200, 200, 255]);
        assert_eq!(pixel_at(frame, 120, 50, 59), [200, 200, 200, 255]);
    }

    #[test]
    fn cover_box_stays_locked_during_two_times_zoom() {
        let secret = [255, 0, 0];
        let cover_rgb = [12, 34, 56];
        let mut src = make_source(100, 100, [210, 210, 210, 255]);
        paint_rect(&mut src, 100, 20, 30, 40, 50, [secret[0], secret[1], secret[2], 255]);

        let cover = CoverBox {
            x: 0.20,
            y: 0.30,
            w: 0.20,
            h: 0.20,
            rgb: cover_rgb,
        };
        let mut renderer = StageRenderer::new(base_plan(120, 120, 10, 0, vec![cover])).expect("valid plan");
        let zoomed = clamp_viewport(0.30, 0.40, 2.0);
        let frame = renderer.render_frame(100, 100, &src, zoomed).expect("render 2x zoom");

        assert_eq!(count_rgb(frame, secret), 0);
        // With viewport [0.05..0.55] x [0.15..0.65], cover [0.20..0.40] x [0.30..0.50] maps to [30..70] x [30..70].
        for y in 40..80 {
            for x in 40..80 {
                assert_eq!(pixel_at(frame, 120, x, y), [12, 34, 56, 255]);
            }
        }
        assert_eq!(pixel_at(frame, 120, 39, 40), [210, 210, 210, 255]);
        assert_eq!(pixel_at(frame, 120, 80, 79), [210, 210, 210, 255]);
    }

    #[test]
    fn cover_box_stays_locked_during_fractional_offset_zoom() {
        let secret = [255, 0, 128];
        let cover_rgb = [5, 10, 15];
        let mut src = make_source(100, 100, [240, 240, 240, 255]);
        paint_rect(&mut src, 100, 29, 29, 31, 31, [secret[0], secret[1], secret[2], 255]);

        let cover = CoverBox {
            x: 0.29,
            y: 0.29,
            w: 0.02,
            h: 0.02,
            rgb: cover_rgb,
        };
        let mut renderer = StageRenderer::new(base_plan(100, 100, 8, 0, vec![cover])).expect("valid plan");
        let zoomed = clamp_viewport(0.363, 0.437, 2.0);
        let frame = renderer
            .render_frame(100, 100, &src, zoomed)
            .expect("render fractional zoom");

        assert_eq!(count_rgb(frame, secret), 0);
        assert!(count_rgb(frame, cover_rgb) > 0);
    }

    #[test]
    fn rounded_corners_reveal_background_at_corner_pixels() {
        let plan = base_plan(100, 100, 10, 12, Vec::new());
        let mut renderer = StageRenderer::new(plan.clone()).expect("valid plan");
        let src = make_source(80, 80, [0, 255, 255, 255]);
        let frame = renderer
            .render_frame(80, 80, &src, clamp_viewport(0.5, 0.5, 1.0))
            .expect("render rounded corners");

        let expected_top_bg = [
            lerp_u8(plan.bg_top[0], plan.bg_bottom[0], 10.0 / 99.0),
            lerp_u8(plan.bg_top[1], plan.bg_bottom[1], 10.0 / 99.0),
            lerp_u8(plan.bg_top[2], plan.bg_bottom[2], 10.0 / 99.0),
            255,
        ];
        let expected_bot_bg = [
            lerp_u8(plan.bg_top[0], plan.bg_bottom[0], 89.0 / 99.0),
            lerp_u8(plan.bg_top[1], plan.bg_bottom[1], 89.0 / 99.0),
            lerp_u8(plan.bg_top[2], plan.bg_bottom[2], 89.0 / 99.0),
            255,
        ];

        assert_eq!(pixel_at(frame, 100, 10, 10), expected_top_bg);
        assert_eq!(pixel_at(frame, 100, 89, 10), expected_top_bg);
        assert_eq!(pixel_at(frame, 100, 10, 89), expected_bot_bg);
        assert_eq!(pixel_at(frame, 100, 89, 89), expected_bot_bg);
        // The inset frame center remains the source colour.
        assert_eq!(pixel_at(frame, 100, 50, 50), [0, 255, 255, 255]);
    }

    #[test]
    fn buffer_capacity_stays_unchanged_after_one_thousand_frames() {
        let cover = CoverBox {
            x: 0.1,
            y: 0.1,
            w: 0.25,
            h: 0.2,
            rgb: [0, 0, 0],
        };
        let mut renderer = StageRenderer::new(base_plan(160, 120, 8, 10, vec![cover])).expect("valid plan");
        let src = make_source(160, 120, [90, 120, 150, 255]);
        let initial_capacity = renderer.buffer_capacity();

        for i in 0..1_000 {
            let t = (i % 100) as f64 / 100.0;
            let vp = clamp_viewport(0.25 + t * 0.5, 0.5, 1.0 + t);
            let frame = renderer.render_frame(160, 120, &src, vp).expect("render frame");
            assert_eq!(frame.len(), 160 * 120 * 4);
        }

        assert_eq!(renderer.buffer_capacity(), initial_capacity);
    }

    #[test]
    fn hostile_stage_plans_return_errors_without_panic() {
        assert!(StageRenderer::new(base_plan(0, 100, 0, 0, Vec::new())).is_err());
        assert!(StageRenderer::new(base_plan(100, 0, 0, 0, Vec::new())).is_err());
        assert!(StageRenderer::new(base_plan(MAX_DIMENSION + 1, 100, 0, 0, Vec::new())).is_err());
        assert!(matches!(
            StageRenderer::new(base_plan(MAX_DIMENSION, MAX_DIMENSION, 0, 0, Vec::new())),
            Err(FfError::MemoryBudget { .. })
        ));
        assert!(StageRenderer::new(base_plan(100, 100, 50, 0, Vec::new())).is_err());
        assert!(StageRenderer::new(base_plan(100, 100, u32::MAX, 0, Vec::new())).is_err());

        let nan_cover = CoverBox {
            x: f64::NAN,
            y: 0.0,
            w: 0.1,
            h: 0.1,
            rgb: [0, 0, 0],
        };
        assert!(StageRenderer::new(base_plan(64, 64, 0, 0, vec![nan_cover])).is_err());

        let neg_cover = CoverBox {
            x: 0.1,
            y: 0.1,
            w: -0.1,
            h: 0.1,
            rgb: [0, 0, 0],
        };
        assert!(StageRenderer::new(base_plan(64, 64, 0, 0, vec![neg_cover])).is_err());

        let too_many_covers = vec![
            CoverBox {
                x: 0.0,
                y: 0.0,
                w: 0.01,
                h: 0.01,
                rgb: [0, 0, 0],
            };
            MAX_COVERS + 1
        ];
        assert!(StageRenderer::new(base_plan(64, 64, 0, 0, too_many_covers)).is_err());
    }

    #[test]
    fn hostile_source_frames_and_viewports_return_errors_without_panic() {
        let mut renderer = StageRenderer::new(base_plan(64, 64, 4, 4, Vec::new())).expect("valid plan");
        let full = clamp_viewport(0.5, 0.5, 1.0);
        let tiny = vec![0u8; 4];

        assert!(renderer.render_frame(0, 10, &tiny, full).is_err());
        assert!(renderer.render_frame(10, 0, &tiny, full).is_err());
        assert!(renderer.render_frame(MAX_DIMENSION + 1, 10, &tiny, full).is_err());
        assert!(renderer.render_frame(10, 10, &tiny, full).is_err());

        let src = make_source(10, 10, [100, 100, 100, 255]);
        let bad_vp_nan = Viewport {
            cx: 0.5,
            cy: 0.5,
            scale: 1.0,
            left: f64::NAN,
            top: 0.0,
            width: 1.0,
            height: 1.0,
        };
        assert!(renderer.render_frame(10, 10, &src, bad_vp_nan).is_err());

        let bad_vp_zero = Viewport {
            cx: 0.5,
            cy: 0.5,
            scale: 1.0,
            left: 0.2,
            top: 0.2,
            width: 0.0,
            height: 0.5,
        };
        assert!(renderer.render_frame(10, 10, &src, bad_vp_zero).is_err());

        let outside_vp = Viewport {
            cx: 2.0,
            cy: 2.0,
            scale: 1.0,
            left: 1.5,
            top: 1.5,
            width: 0.5,
            height: 0.5,
        };
        assert!(renderer.render_frame(10, 10, &src, outside_vp).is_err());
    }
}
