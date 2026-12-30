//! Shared motion math for screen-recording auto-zoom, pointer smoothing and camera placement.
//!
//! Mirrors `apps/desktop/src/capture/studio/motion.ts` so preview and export agree.
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

pub const DEFAULT_AUTO_ZOOM_SCALE: f64 = 2.0;
pub const DEFAULT_AUTO_ZOOM_LEAD_IN_MS: f64 = 300.0;
pub const DEFAULT_AUTO_ZOOM_HOLD_MS: f64 = 1200.0;
pub const DEFAULT_AUTO_ZOOM_MERGE_GAP_MS: f64 = 600.0;
pub const DEFAULT_AUTO_ZOOM_REST_RADIUS: f64 = 0.04;
pub const DEFAULT_AUTO_ZOOM_REST_MIN_MS: f64 = 700.0;

pub const DEFAULT_RAMP_MS: f64 = 350.0;
pub const DEFAULT_SMOOTHING: f64 = 0.25;
pub const DEFAULT_CAMERA_MARGIN: f64 = 0.04;

const GROUP_FIT_PADDING: f64 = 0.05;
const TIME_EPSILON_MS: f64 = 1e-9;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PointerSample {
    pub t_ms: f64,
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub click: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZoomWindow {
    pub start_ms: f64,
    pub end_ms: f64,
    pub cx: f64,
    pub cy: f64,
    pub scale: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Viewport {
    pub cx: f64,
    pub cy: f64,
    pub scale: f64,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PointerAt {
    pub x: f64,
    pub y: f64,
    pub click: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraSlot {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

struct RawWindow {
    start_ms: f64,
    end_ms: f64,
    points: Vec<(f64, f64)>,
}

fn finite_or(value: f64, fallback: f64) -> f64 {
    if value.is_finite() {
        value
    } else {
        fallback
    }
}

fn clamp(value: f64, min: f64, max: f64) -> f64 {
    if value.is_nan() || value < min {
        return min;
    }
    if value > max {
        return max;
    }
    value
}

fn cmp_finite(a: f64, b: f64) -> Ordering {
    // Non-finite values are filtered before sorting; fall back to Equal to match JS tie-breaking.
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

fn sort_samples(samples: &[PointerSample], duration_ms: Option<f64>) -> Vec<PointerSample> {
    let mut indexed = Vec::with_capacity(samples.len());
    for (index, s) in samples.iter().enumerate() {
        if !s.t_ms.is_finite() || !s.x.is_finite() || !s.y.is_finite() {
            continue;
        }
        if let Some(dur) = duration_ms {
            if s.t_ms < 0.0 || s.t_ms > dur {
                continue;
            }
        }
        indexed.push((
            index,
            PointerSample {
                t_ms: s.t_ms,
                x: clamp(s.x, 0.0, 1.0),
                y: clamp(s.y, 0.0, 1.0),
                click: s.click,
            },
        ));
    }
    indexed.sort_by(|a, b| cmp_finite(a.1.t_ms, b.1.t_ms).then_with(|| a.0.cmp(&b.0)));
    indexed.into_iter().map(|(_, sample)| sample).collect()
}

/// Smooth cubic ease from 0 to 1, clamped outside that range.
pub fn ease_in_out_cubic(t: f64) -> f64 {
    let x = clamp(t, 0.0, 1.0);
    if x < 0.5 {
        return 4.0 * x * x * x;
    }
    let f = -2.0 * x + 2.0;
    1.0 - (f * f * f) / 2.0
}

/// Normalises a viewport with scale >= 1 so it never extends past [0, 1] on either axis.
pub fn clamp_viewport(cx: f64, cy: f64, scale: f64) -> Viewport {
    let safe_scale = finite_or(scale, 1.0).max(1.0);
    let width = clamp(1.0 / safe_scale, 0.0, 1.0);
    let height = width;
    let half_w = width / 2.0;
    let half_h = height / 2.0;
    let clamped_cx = clamp(finite_or(cx, 0.5), half_w, 1.0 - half_w);
    let clamped_cy = clamp(finite_or(cy, 0.5), half_h, 1.0 - half_h);
    let left = clamp(clamped_cx - half_w, 0.0, 1.0 - width);
    let top = clamp(clamped_cy - half_h, 0.0, 1.0 - height);
    Viewport {
        cx: left + half_w,
        cy: top + half_h,
        scale: safe_scale,
        left,
        top,
        width,
        height,
    }
}

fn resting_windows(
    sorted: &[PointerSample],
    duration_ms: f64,
    lead_in_ms: f64,
    hold_ms: f64,
    rest_radius: f64,
    rest_min_ms: f64,
) -> Vec<RawWindow> {
    let mut windows = Vec::new();
    let mut start_idx = 0;
    while let Some(&first) = sorted.get(start_idx) {
        let mut end_idx = start_idx;
        let mut sum_x = first.x;
        let mut sum_y = first.y;
        let mut count = 1.0_f64;
        while let Some(&candidate) = sorted.get(end_idx + 1) {
            if (candidate.x - first.x).hypot(candidate.y - first.y) > rest_radius {
                break;
            }
            end_idx += 1;
            sum_x += candidate.x;
            sum_y += candidate.y;
            count += 1.0;
        }
        if let Some(&last) = sorted.get(end_idx) {
            if last.t_ms - first.t_ms >= rest_min_ms {
                let start_ms = clamp(first.t_ms - lead_in_ms, 0.0, duration_ms);
                let end_ms = clamp((first.t_ms + hold_ms).max(last.t_ms), 0.0, duration_ms);
                if end_ms > start_ms {
                    windows.push(RawWindow {
                        start_ms,
                        end_ms,
                        points: vec![(sum_x / count, sum_y / count)],
                    });
                }
            }
        }
        start_idx = end_idx + 1;
    }
    windows
}

/// Builds non-overlapping zoom windows from clicks, or resting clusters when no clicks exist.
pub fn auto_zooms(samples: &[PointerSample], duration_ms: f64) -> Vec<ZoomWindow> {
    if !duration_ms.is_finite() || duration_ms <= 0.0 || samples.is_empty() {
        return Vec::new();
    }
    let scale = DEFAULT_AUTO_ZOOM_SCALE;
    let lead_in_ms = DEFAULT_AUTO_ZOOM_LEAD_IN_MS;
    let hold_ms = DEFAULT_AUTO_ZOOM_HOLD_MS;
    let merge_gap_ms = DEFAULT_AUTO_ZOOM_MERGE_GAP_MS;
    let rest_radius = DEFAULT_AUTO_ZOOM_REST_RADIUS;
    let rest_min_ms = DEFAULT_AUTO_ZOOM_REST_MIN_MS;

    let sorted = sort_samples(samples, Some(duration_ms));
    if sorted.is_empty() {
        return Vec::new();
    }

    let clicks: Vec<&PointerSample> = sorted.iter().filter(|sample| sample.click).collect();
    let mut raw: Vec<RawWindow> = if !clicks.is_empty() {
        clicks
            .into_iter()
            .filter_map(|click| {
                let start_ms = clamp(click.t_ms - lead_in_ms, 0.0, duration_ms);
                let end_ms = clamp(click.t_ms + hold_ms, 0.0, duration_ms);
                if end_ms > start_ms {
                    Some(RawWindow {
                        start_ms,
                        end_ms,
                        points: vec![(click.x, click.y)],
                    })
                } else {
                    None
                }
            })
            .collect()
    } else {
        resting_windows(&sorted, duration_ms, lead_in_ms, hold_ms, rest_radius, rest_min_ms)
    };

    if raw.is_empty() {
        return Vec::new();
    }

    raw.sort_by(|a, b| cmp_finite(a.start_ms, b.start_ms).then_with(|| cmp_finite(a.end_ms, b.end_ms)));

    let mut raw_iter = raw.into_iter();
    let Some(first_raw) = raw_iter.next() else {
        return Vec::new();
    };
    let mut merged = vec![first_raw];
    for next in raw_iter {
        if let Some(current) = merged.last_mut() {
            if next.start_ms - current.end_ms <= merge_gap_ms {
                current.end_ms = current.end_ms.max(next.end_ms);
                current.points.extend(next.points);
                continue;
            }
        }
        merged.push(next);
    }

    merged
        .into_iter()
        .map(|group| {
            let mut min_x = 1.0_f64;
            let mut max_x = 0.0_f64;
            let mut min_y = 1.0_f64;
            let mut max_y = 0.0_f64;
            for &(px, py) in &group.points {
                if px < min_x {
                    min_x = px;
                }
                if px > max_x {
                    max_x = px;
                }
                if py < min_y {
                    min_y = py;
                }
                if py > max_y {
                    max_y = py;
                }
            }
            let raw_cx = (min_x + max_x) / 2.0;
            let raw_cy = (min_y + max_y) / 2.0;
            let mut group_scale = scale;
            if group.points.len() > 1 {
                // Expand the merged view whenever grouped clicks are wider than the default zoom frame.
                let needed = (max_x - min_x).max(max_y - min_y) + 2.0 * GROUP_FIT_PADDING;
                if needed > 0.0 {
                    group_scale = scale.min((1.0 / needed).max(1.0));
                }
            }
            let fitted = clamp_viewport(raw_cx, raw_cy, group_scale);
            ZoomWindow {
                start_ms: group.start_ms,
                end_ms: group.end_ms,
                cx: fitted.cx,
                cy: fitted.cy,
                scale: fitted.scale,
            }
        })
        .collect()
}

fn window_weight(time_ms: f64, zoom: &ZoomWindow, ramp_ms: f64) -> f64 {
    let span = zoom.end_ms - zoom.start_ms;
    if span <= 0.0 || time_ms <= zoom.start_ms || time_ms >= zoom.end_ms {
        return 0.0;
    }
    let effective_ramp = ramp_ms.max(0.0).min(span / 2.0);
    if effective_ramp <= 0.0 {
        return 1.0;
    }
    if time_ms < zoom.start_ms + effective_ramp {
        return ease_in_out_cubic((time_ms - zoom.start_ms) / effective_ramp);
    }
    if time_ms > zoom.end_ms - effective_ramp {
        return ease_in_out_cubic((zoom.end_ms - time_ms) / effective_ramp);
    }
    1.0
}

/// Computes the active viewport at `time_ms`, easing edges over `ramp_ms` so target points stay inside.
pub fn viewport_at(time_ms: f64, zooms: &[ZoomWindow], ramp_ms: f64) -> Viewport {
    let t = finite_or(time_ms, 0.0);
    let safe_ramp = finite_or(ramp_ms, DEFAULT_RAMP_MS).max(0.0);
    let mut best_zoom: Option<&ZoomWindow> = None;
    let mut best_weight = 0.0_f64;

    for zoom in zooms {
        if !zoom.start_ms.is_finite() || !zoom.end_ms.is_finite() {
            continue;
        }
        let weight = window_weight(t, zoom, safe_ramp);
        if weight > best_weight {
            best_weight = weight;
            best_zoom = Some(zoom);
        }
    }

    let Some(best_zoom) = best_zoom else {
        return clamp_viewport(0.5, 0.5, 1.0);
    };
    if best_weight <= 0.0 {
        return clamp_viewport(0.5, 0.5, 1.0);
    }

    let target = clamp_viewport(best_zoom.cx, best_zoom.cy, best_zoom.scale);
    // Interpolate the viewport rectangle edges so every point inside the target remains inside while ramping.
    let left = best_weight * target.left;
    let top = best_weight * target.top;
    let width = 1.0 + best_weight * (target.width - 1.0);
    let scale = if width > 0.0 { 1.0 / width } else { 1.0 };
    clamp_viewport(left + width / 2.0, top + width / 2.0, scale)
}

fn smoothed_anchor(sorted: &[PointerSample], index: usize, smoothing: f64) -> (f64, f64) {
    let Some(current) = sorted.get(index) else {
        return (0.5, 0.5);
    };
    if index == 0 || index == sorted.len() - 1 || current.click || smoothing <= 0.0 {
        return (current.x, current.y);
    }
    let (Some(prev), Some(next)) = (sorted.get(index - 1), sorted.get(index + 1)) else {
        return (current.x, current.y);
    };
    let avg_x = (prev.x + next.x) / 2.0;
    let avg_y = (prev.y + next.y) / 2.0;
    (
        current.x + smoothing * (avg_x - current.x),
        current.y + smoothing * (avg_y - current.y),
    )
}

/// Smoothly interpolates pointer motion while keeping every click point exact at its timestamp.
pub fn smooth_pointer_at(time_ms: f64, samples: &[PointerSample], smoothing: f64) -> PointerAt {
    let sorted = sort_samples(samples, None);
    let (Some(first), Some(last)) = (sorted.first(), sorted.last()) else {
        return PointerAt {
            x: 0.5,
            y: 0.5,
            click: false,
        };
    };

    let t = finite_or(time_ms, first.t_ms);
    let s = clamp(finite_or(smoothing, DEFAULT_SMOOTHING), 0.0, 1.0);

    let mut exact_match_idx: Option<usize> = None;
    for (idx, sample) in sorted.iter().enumerate() {
        if (sample.t_ms - t).abs() <= TIME_EPSILON_MS {
            if sample.click {
                return PointerAt {
                    x: sample.x,
                    y: sample.y,
                    click: true,
                };
            }
            if exact_match_idx.is_none() {
                exact_match_idx = Some(idx);
            }
        }
    }
    if let Some(idx) = exact_match_idx {
        let (x, y) = smoothed_anchor(&sorted, idx, s);
        return PointerAt { x, y, click: false };
    }

    if t <= first.t_ms {
        return PointerAt {
            x: first.x,
            y: first.y,
            click: false,
        };
    }
    if t >= last.t_ms {
        return PointerAt {
            x: last.x,
            y: last.y,
            click: false,
        };
    }

    let mut left_idx = 0;
    for i in 0..sorted.len().saturating_sub(1) {
        if let (Some(a), Some(b)) = (sorted.get(i), sorted.get(i + 1)) {
            if t >= a.t_ms && t <= b.t_ms {
                left_idx = i;
                break;
            }
        }
    }

    let (Some(a), Some(b)) = (sorted.get(left_idx), sorted.get(left_idx + 1)) else {
        return PointerAt {
            x: last.x,
            y: last.y,
            click: false,
        };
    };
    let dt = b.t_ms - a.t_ms;
    if dt <= 0.0 {
        return PointerAt {
            x: b.x,
            y: b.y,
            click: b.click,
        };
    }

    let u = clamp((t - a.t_ms) / dt, 0.0, 1.0);
    let k = (1.0 - s) * u + s * ease_in_out_cubic(u);
    let (pax, pay) = smoothed_anchor(&sorted, left_idx, s);
    let (pbx, pby) = smoothed_anchor(&sorted, left_idx + 1, s);
    PointerAt {
        x: pax + (pbx - pax) * k,
        y: pay + (pby - pay) * k,
        click: false,
    }
}

fn point_in_slot(px: f64, py: f64, slot: CameraSlot) -> bool {
    px >= slot.x && px <= slot.x + slot.w && py >= slot.y && py <= slot.y + slot.h
}

/// Places the camera in a corner that stays clear of the pointer, starting from bottom-right.
pub fn camera_away_from_pointer(pointer_x: f64, pointer_y: f64, cam_w: f64, cam_h: f64, margin: f64) -> CameraSlot {
    let px = clamp(finite_or(pointer_x, 0.5), 0.0, 1.0);
    let py = clamp(finite_or(pointer_y, 0.5), 0.0, 1.0);
    let w = clamp(finite_or(cam_w, 0.18), 0.0, 1.0);
    let h = clamp(finite_or(cam_h, 0.18), 0.0, 1.0);
    let m = clamp(finite_or(margin, DEFAULT_CAMERA_MARGIN), 0.0, 0.45);

    let mx = m.min(((1.0 - w) / 2.0).max(0.0));
    let my = m.min(((1.0 - h) / 2.0).max(0.0));
    let left_x = mx;
    let right_x = 1.0 - w - mx;
    let top_y = my;
    let bottom_y = 1.0 - h - my;

    let candidates = [
        CameraSlot {
            x: right_x,
            y: bottom_y,
            w,
            h,
        },
        CameraSlot {
            x: left_x,
            y: bottom_y,
            w,
            h,
        },
        CameraSlot {
            x: right_x,
            y: top_y,
            w,
            h,
        },
        CameraSlot {
            x: left_x,
            y: top_y,
            w,
            h,
        },
    ];

    for slot in candidates {
        if !point_in_slot(px, py, slot) {
            return slot;
        }
    }

    let mut farthest = candidates[0];
    let mut best_dist_sq = -1.0_f64;
    for slot in candidates {
        let dx = slot.x + slot.w / 2.0 - px;
        let dy = slot.y + slot.h / 2.0 - py;
        let dist_sq = dx * dx + dy * dy;
        if dist_sq > best_dist_sq {
            best_dist_sq = dist_sq;
            farthest = slot;
        }
    }
    farthest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Fixture {
        tolerance: f64,
        cases: Vec<FixtureCase>,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct FixtureCase {
        name: String,
        duration_ms: f64,
        samples: Vec<PointerSample>,
        zooms: Vec<ZoomWindow>,
        viewport_checks: Vec<ViewportCheck>,
        pointer_checks: Vec<PointerCheck>,
        camera_checks: Vec<CameraCheck>,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ViewportCheck {
        time_ms: f64,
        expected: Viewport,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct PointerCheck {
        time_ms: f64,
        expected: PointerAt,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct CameraCheck {
        pointer_x: f64,
        pointer_y: f64,
        cam_w: f64,
        cam_h: f64,
        margin: f64,
        expected: CameraSlot,
    }

    fn assert_close(actual: f64, expected: f64, tol: f64, label: &str) {
        assert!(
            (actual - expected).abs() <= tol,
            "{label}: expected {expected}, got {actual} (tol {tol})"
        );
    }

    #[test]
    fn shared_motion_fixture_matches_in_rust() {
        let raw = include_str!("../../../tests/fixtures/capture-motion.json");
        let fixture: Fixture = serde_json::from_str(raw).unwrap();
        let tol = fixture.tolerance;

        let names: Vec<&str> = fixture.cases.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["no_clicks", "one_click", "many_clicks", "corner_click", "short_video"]
        );

        for case in &fixture.cases {
            let zooms = auto_zooms(&case.samples, case.duration_ms);
            assert_eq!(zooms.len(), case.zooms.len(), "{}: zoom count", case.name);
            for (i, (actual, expected)) in zooms.iter().zip(&case.zooms).enumerate() {
                let tag = format!("{} zoom[{i}]", case.name);
                assert_close(actual.start_ms, expected.start_ms, tol, &format!("{tag}.start_ms"));
                assert_close(actual.end_ms, expected.end_ms, tol, &format!("{tag}.end_ms"));
                assert_close(actual.cx, expected.cx, tol, &format!("{tag}.cx"));
                assert_close(actual.cy, expected.cy, tol, &format!("{tag}.cy"));
                assert_close(actual.scale, expected.scale, tol, &format!("{tag}.scale"));
            }

            for (i, check) in case.viewport_checks.iter().enumerate() {
                let actual = viewport_at(check.time_ms, &zooms, DEFAULT_RAMP_MS);
                let expected = check.expected;
                let tag = format!("{} viewport[{i}] @{}", case.name, check.time_ms);
                assert_close(actual.cx, expected.cx, tol, &format!("{tag}.cx"));
                assert_close(actual.cy, expected.cy, tol, &format!("{tag}.cy"));
                assert_close(actual.scale, expected.scale, tol, &format!("{tag}.scale"));
                assert_close(actual.left, expected.left, tol, &format!("{tag}.left"));
                assert_close(actual.top, expected.top, tol, &format!("{tag}.top"));
                assert_close(actual.width, expected.width, tol, &format!("{tag}.width"));
                assert_close(actual.height, expected.height, tol, &format!("{tag}.height"));
            }

            for (i, check) in case.pointer_checks.iter().enumerate() {
                let actual = smooth_pointer_at(check.time_ms, &case.samples, DEFAULT_SMOOTHING);
                let expected = check.expected;
                let tag = format!("{} pointer[{i}] @{}", case.name, check.time_ms);
                assert_close(actual.x, expected.x, tol, &format!("{tag}.x"));
                assert_close(actual.y, expected.y, tol, &format!("{tag}.y"));
                assert_eq!(actual.click, expected.click, "{tag}.click");
            }

            for (i, check) in case.camera_checks.iter().enumerate() {
                let actual =
                    camera_away_from_pointer(check.pointer_x, check.pointer_y, check.cam_w, check.cam_h, check.margin);
                let expected = check.expected;
                let tag = format!("{} camera[{i}]", case.name);
                assert_close(actual.x, expected.x, tol, &format!("{tag}.x"));
                assert_close(actual.y, expected.y, tol, &format!("{tag}.y"));
                assert_close(actual.w, expected.w, tol, &format!("{tag}.w"));
                assert_close(actual.h, expected.h, tol, &format!("{tag}.h"));
            }
        }
    }

    #[test]
    fn handles_edge_and_non_finite_inputs() {
        assert_eq!(ease_in_out_cubic(f64::NAN), 0.0);
        assert_eq!(ease_in_out_cubic(-2.0), 0.0);
        assert_eq!(ease_in_out_cubic(2.0), 1.0);
        assert_eq!(ease_in_out_cubic(0.5), 0.5);

        let full = clamp_viewport(f64::NAN, f64::INFINITY, f64::NEG_INFINITY);
        assert_eq!(
            full,
            Viewport {
                cx: 0.5,
                cy: 0.5,
                scale: 1.0,
                left: 0.0,
                top: 0.0,
                width: 1.0,
                height: 1.0,
            }
        );

        assert!(auto_zooms(&[], 5000.0).is_empty());
        assert!(auto_zooms(&[], f64::NAN).is_empty());
        assert_eq!(
            smooth_pointer_at(100.0, &[], DEFAULT_SMOOTHING),
            PointerAt {
                x: 0.5,
                y: 0.5,
                click: false,
            }
        );
    }
}
