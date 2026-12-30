//! Scroll frame joining with fixed header/footer handling and known-distance tie-breaking.

pub const MAX_SCROLL_HEIGHT: u32 = 30_000;
pub const MAX_SCROLL_WIDTH: u32 = 16_384;

const MAX_SAMPLE_COLS: u32 = 128;
const MAX_FIXED_BAND_PX: u32 = 240;
const MIN_FIXED_BAND_PX: u32 = 4;
const ROW_MATCH_THRESHOLD: f64 = 2.5;
const OVERLAP_MATCH_THRESHOLD: f64 = 4.0;
const TIE_TOLERANCE: f64 = 1.5;
const UNIFORM_TOLERANCE: u8 = 2;
const MIN_OVERLAP_ROWS: u32 = 4;
const CLUSTER_GAP: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrollFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub scroll_hint_px: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScrollOutcome {
    Joined {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        seam_offsets: Vec<u32>,
        uncertain: Vec<u32>,
    },
    SinglePart {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    Failed(String),
}

struct RowSummary {
    samples: Vec<[u8; 4]>,
    uniform_color: Option<[u8; 4]>,
    in_flat_run: bool,
}

#[derive(Clone, Copy)]
struct OverlapCandidate {
    ov: u32,
    inf_diff: f64,
}

/// Returns `"auto"` when automatic scroll capture is supported, or `"guided"`
/// on Wayland or when accessibility permission is denied.
pub fn scroll_mode_for(wayland: bool, accessibility_allowed: bool) -> &'static str {
    if wayland || !accessibility_allowed {
        "guided"
    } else {
        "auto"
    }
}

/// Counts identical top rows shared by two consecutive frames (such as a fixed
/// navigation bar) so they are excluded from overlap matching without losing content.
pub fn detect_fixed_header(a: &ScrollFrame, b: &ScrollFrame) -> u32 {
    if !frames_comparable(a, b) {
        return 0;
    }
    let min_h = a.height.min(b.height);
    let max_header = ((min_h.saturating_mul(35)) / 100).min(MAX_FIXED_BAND_PX);
    if max_header < MIN_FIXED_BAND_PX {
        return 0;
    }
    let cols = sample_columns(a.width);
    let mut h = 0u32;
    while h < max_header && row_diff_cols(a, h, b, h, &cols) < ROW_MATCH_THRESHOLD {
        h += 1;
    }
    // Ignore tiny borders and frames that match too far down to be a header.
    if h >= MIN_FIXED_BAND_PX && h < max_header {
        h
    } else {
        0
    }
}

/// Finds the vertical overlap (in rows) between the bottom of `a` and top of `b`
/// after skipping `fixed_header` rows from both frames.
///
/// Returns `(overlap_rows, uncertain)`. Uses `b.scroll_hint_px` to break ties
/// when repeated rows or blank gaps make multiple overlaps match equally well.
pub fn find_overlap(a: &ScrollFrame, b: &ScrollFrame, fixed_header: u32) -> (u32, bool) {
    find_overlap_in_region(a, b, fixed_header, 0)
}

/// Joins consecutive RGBA frames into one vertical image while keeping fixed
/// headers and footers once, resolving ambiguous overlaps with `scroll_hint_px`,
/// and capping total height at `MAX_SCROLL_HEIGHT`.
pub fn join_scroll_frames(frames: &[ScrollFrame]) -> ScrollOutcome {
    let Some(first) = frames.first() else {
        return ScrollOutcome::Failed("No scroll frames were provided.".to_string());
    };
    if let Err(msg) = validate_frame(first, 1) {
        return ScrollOutcome::Failed(msg);
    }
    if frames.len() == 1 {
        if first.height > MAX_SCROLL_HEIGHT {
            return ScrollOutcome::Failed(format!(
                "Frame 1 height ({} px) exceeds the maximum of {} px.",
                first.height, MAX_SCROLL_HEIGHT
            ));
        }
        return ScrollOutcome::SinglePart {
            width: first.width,
            height: first.height,
            rgba: first.rgba.clone(),
        };
    }

    for (idx, frame) in frames.iter().enumerate().skip(1) {
        if let Err(msg) = validate_frame(frame, idx + 1) {
            return ScrollOutcome::Failed(msg);
        }
        if frame.width != first.width {
            return ScrollOutcome::Failed(format!(
                "Frame {} has width {} px, expected {} px; frames must keep the same width.",
                idx + 1,
                frame.width,
                first.width
            ));
        }
    }

    let width = first.width;
    let Some(row_bytes) = (width as usize).checked_mul(4) else {
        return ScrollOutcome::Failed("Frame width overflows buffer size.".to_string());
    };

    let initial_rows = first.height.min(MAX_SCROLL_HEIGHT);
    let Some(initial_bytes) = (initial_rows as usize).checked_mul(row_bytes) else {
        return ScrollOutcome::Failed("Frame dimensions overflow buffer size.".to_string());
    };

    let mut rgba = Vec::new();
    if rgba.try_reserve(initial_bytes).is_err() {
        return ScrollOutcome::Failed("Not enough memory to join scroll frames.".to_string());
    }
    rgba.extend_from_slice(&first.rgba[..initial_bytes]);
    let mut out_height = initial_rows;
    let mut seam_offsets = Vec::new();
    let mut uncertain = Vec::new();

    if first.height >= MAX_SCROLL_HEIGHT {
        return ScrollOutcome::Joined {
            width,
            height: out_height,
            rgba,
            seam_offsets,
            uncertain,
        };
    }

    for idx in 1..frames.len() {
        let prev = &frames[idx - 1];
        let curr = &frames[idx];
        let fixed_header = detect_fixed_header(prev, curr);
        let fixed_footer = detect_fixed_footer(prev, curr, fixed_header);
        let (overlap, is_uncertain) = find_overlap_in_region(prev, curr, fixed_header, fixed_footer);

        let curr_content_end = curr.height.saturating_sub(fixed_footer);
        let new_start = fixed_header.saturating_add(overlap).min(curr_content_end);
        let new_rows = curr_content_end.saturating_sub(new_start);

        if new_rows == 0 {
            continue;
        }

        // Remove the previous frame's trailing footer before appending new content
        // so the shared footer appears only once at the bottom of the joined image.
        let strip_rows = fixed_footer.min(out_height.saturating_sub(fixed_header));
        if strip_rows > 0 {
            let new_len = rgba.len() - (strip_rows as usize) * row_bytes;
            rgba.truncate(new_len);
            out_height -= strip_rows;
        }

        let remaining_after_footer = MAX_SCROLL_HEIGHT
            .saturating_sub(out_height)
            .saturating_sub(fixed_footer);
        let copy_rows = new_rows.min(remaining_after_footer);

        if copy_rows > 0 {
            let seam_y = out_height;
            let src_start = (new_start as usize) * row_bytes;
            let src_len = (copy_rows as usize) * row_bytes;
            if rgba.try_reserve(src_len).is_err() {
                return ScrollOutcome::Failed("Not enough memory to join remaining scroll frames.".to_string());
            }
            rgba.extend_from_slice(&curr.rgba[src_start..src_start + src_len]);
            out_height += copy_rows;
            seam_offsets.push(seam_y);
            if is_uncertain {
                uncertain.push(seam_y);
            }
        }

        if fixed_footer > 0 {
            let footer_rows = fixed_footer.min(MAX_SCROLL_HEIGHT.saturating_sub(out_height));
            if footer_rows > 0 {
                let src_start = ((curr.height - footer_rows) as usize) * row_bytes;
                let src_len = (footer_rows as usize) * row_bytes;
                if rgba.try_reserve(src_len).is_err() {
                    return ScrollOutcome::Failed("Not enough memory to append the shared footer.".to_string());
                }
                rgba.extend_from_slice(&curr.rgba[src_start..src_start + src_len]);
                out_height += footer_rows;
            }
        }

        if copy_rows < new_rows || out_height >= MAX_SCROLL_HEIGHT {
            break;
        }
    }

    ScrollOutcome::Joined {
        width,
        height: out_height,
        rgba,
        seam_offsets,
        uncertain,
    }
}

fn validate_frame(frame: &ScrollFrame, one_based_index: usize) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Err(format!(
            "Frame {} has empty dimensions ({}x{}).",
            one_based_index, frame.width, frame.height
        ));
    }
    if frame.width > MAX_SCROLL_WIDTH {
        return Err(format!(
            "Frame {} width ({} px) exceeds the maximum of {} px.",
            one_based_index, frame.width, MAX_SCROLL_WIDTH
        ));
    }
    let expected = (frame.width as usize)
        .checked_mul(frame.height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| {
            format!(
                "Frame {} dimensions ({}x{}) overflow buffer size.",
                one_based_index, frame.width, frame.height
            )
        })?;
    if frame.rgba.len() != expected {
        return Err(format!(
            "Frame {} has {} bytes, expected {} for {}x{} RGBA.",
            one_based_index,
            frame.rgba.len(),
            expected,
            frame.width,
            frame.height
        ));
    }
    Ok(())
}

fn frames_comparable(a: &ScrollFrame, b: &ScrollFrame) -> bool {
    if a.width == 0 || a.height == 0 || b.width == 0 || b.height == 0 || a.width != b.width {
        return false;
    }
    let a_expected = (a.width as usize)
        .checked_mul(a.height as usize)
        .and_then(|p| p.checked_mul(4));
    let b_expected = (b.width as usize)
        .checked_mul(b.height as usize)
        .and_then(|p| p.checked_mul(4));
    matches!(
        (a_expected, b_expected),
        (Some(ae), Some(be)) if a.rgba.len() >= ae && b.rgba.len() >= be
    )
}

fn detect_fixed_footer(a: &ScrollFrame, b: &ScrollFrame, fixed_header: u32) -> u32 {
    if !frames_comparable(a, b) {
        return 0;
    }
    let min_h = a.height.min(b.height);
    if min_h <= fixed_header {
        return 0;
    }
    let usable = min_h.saturating_sub(fixed_header);
    let max_footer = ((min_h.saturating_mul(35)) / 100)
        .min(MAX_FIXED_BAND_PX)
        .min(usable.saturating_sub(1));
    if max_footer < MIN_FIXED_BAND_PX {
        return 0;
    }
    let cols = sample_columns(a.width);
    let mut f = 0u32;
    while f < max_footer {
        let ya = a.height - 1 - f;
        let yb = b.height - 1 - f;
        if row_diff_cols(a, ya, b, yb, &cols) >= ROW_MATCH_THRESHOLD {
            break;
        }
        f += 1;
    }
    if f < MIN_FIXED_BAND_PX || f >= max_footer {
        return 0;
    }
    // Reject uniform trailing margins that blend into the row above so blank
    // bottom space is not stripped from non-overlapping frames.
    let mut has_variation = false;
    for k in 0..f {
        if !row_is_uniform(a, a.height - 1 - k, &cols) {
            has_variation = true;
            break;
        }
    }
    if !has_variation {
        // Uniform pure-white or transparent trailing margins are page whitespace, not fixed footers.
        let last_off = ((a.height - 1) as usize) * (a.width as usize) * 4 + (*cols.first().unwrap_or(&0) as usize) * 4;
        let sample = canonical_pixel(&a.rgba, last_off);
        let is_blank = sample[3] == 0 || (sample[0] >= 250 && sample[1] >= 250 && sample[2] >= 250);
        if is_blank {
            return 0;
        }
        let a_top = a.height - f;
        let b_top = b.height - f;
        let a_edge = a_top > 0 && row_diff_cols(a, a_top, a, a_top - 1, &cols) >= ROW_MATCH_THRESHOLD;
        let b_edge = b_top > 0 && row_diff_cols(b, b_top, b, b_top - 1, &cols) >= ROW_MATCH_THRESHOLD;
        if !a_edge && !b_edge {
            return 0;
        }
    }
    f
}

fn find_overlap_in_region(a: &ScrollFrame, b: &ScrollFrame, fixed_header: u32, fixed_footer: u32) -> (u32, bool) {
    if !frames_comparable(a, b) {
        return (0, true);
    }
    let a_end = a.height.saturating_sub(fixed_footer);
    let b_end = b.height.saturating_sub(fixed_footer);
    if fixed_header >= a_end || fixed_header >= b_end {
        return (0, true);
    }
    let a_body = a_end - fixed_header;
    let b_body = b_end - fixed_header;
    let max_ov = a_body.min(b_body);
    if max_ov == 0 {
        return (0, true);
    }

    let expected_ov = b.scroll_hint_px.map(|delta| a_body.saturating_sub(delta).min(b_body));
    let cols = sample_columns(a.width);
    let a_rows = summarize_rows(a, fixed_header, a_end, &cols);
    let b_rows = summarize_rows(b, fixed_header, b_end, &cols);

    let min_ov = match expected_ov {
        Some(ov) if ov > 0 && ov < MIN_OVERLAP_ROWS => ov,
        _ => MIN_OVERLAP_ROWS.min(max_ov),
    };
    let min_inf = min_ov.min(MIN_OVERLAP_ROWS) as usize;

    let mut raw_candidates = Vec::new();
    let mut best_inf_diff = f64::INFINITY;

    for ov in min_ov..=max_ov {
        let ov_usize = ov as usize;
        let a_offset = a_rows.len() - ov_usize;
        let budget = OVERLAP_MATCH_THRESHOLD * (ov as f64);
        let mut raw_sum = 0.0f64;
        let mut inf_sum = 0.0f64;
        let mut inf_count = 0usize;
        let mut exceeded = false;

        for k in 0..ov_usize {
            let ra = &a_rows[a_offset + k];
            let rb = &b_rows[k];
            let d = sample_diff(&ra.samples, &rb.samples);
            raw_sum += d;
            if raw_sum > budget {
                exceeded = true;
                break;
            }
            let flat_match = d <= f64::from(UNIFORM_TOLERANCE) && (ra.in_flat_run || rb.in_flat_run);
            if !flat_match {
                inf_sum += d;
                inf_count += 1;
            }
        }

        if exceeded || inf_count < min_inf {
            continue;
        }
        let inf_diff = inf_sum / (inf_count as f64);
        if inf_diff <= OVERLAP_MATCH_THRESHOLD {
            if inf_diff < best_inf_diff {
                best_inf_diff = inf_diff;
            }
            raw_candidates.push(OverlapCandidate { ov, inf_diff });
        }
    }

    if raw_candidates.is_empty() {
        return resolve_blank_or_unmatched(&a_rows, &b_rows, expected_ov);
    }

    let cutoff = (best_inf_diff + TIE_TOLERANCE).min(OVERLAP_MATCH_THRESHOLD);
    let good: Vec<OverlapCandidate> = raw_candidates.into_iter().filter(|c| c.inf_diff <= cutoff).collect();
    let clusters = cluster_candidates(&good, expected_ov);

    if clusters.len() == 1 {
        return (clusters[0].ov, false);
    }

    if let Some(target) = expected_ov {
        // When repeated rows match everywhere and the hint reports a full-page
        // jump (zero overlap), honour zero overlap rather than duplicating rows.
        if target == 0 {
            return (0, false);
        }
        let mut best_dist = u32::MAX;
        for c in &clusters {
            let dist = c.ov.abs_diff(target);
            if dist < best_dist {
                best_dist = dist;
            }
        }
        let tied: Vec<&OverlapCandidate> = clusters.iter().filter(|c| c.ov.abs_diff(target) == best_dist).collect();
        let chosen = pick_best_from_slice(&tied);
        return (chosen.ov, tied.len() > 1);
    }

    // No hint available to break the tie; pick the strongest match (preferring
    // larger overlap on exact score ties) and flag the seam as uncertain.
    let refs: Vec<&OverlapCandidate> = clusters.iter().collect();
    let chosen = pick_best_from_slice(&refs);
    (chosen.ov, true)
}

fn resolve_blank_or_unmatched(a_rows: &[RowSummary], b_rows: &[RowSummary], expected_ov: Option<u32>) -> (u32, bool) {
    let Some(target) = expected_ov else {
        return (0, true);
    };
    if target == 0 {
        return (0, false);
    }
    let ov_usize = target as usize;
    if ov_usize > a_rows.len() || ov_usize > b_rows.len() {
        return (0, true);
    }
    let a_offset = a_rows.len() - ov_usize;
    let budget = OVERLAP_MATCH_THRESHOLD * (target as f64);
    let mut sum = 0.0f64;
    for k in 0..ov_usize {
        sum += sample_diff(&a_rows[a_offset + k].samples, &b_rows[k].samples);
        if sum > budget {
            return (0, true);
        }
    }
    (target, false)
}

fn cluster_candidates(sorted: &[OverlapCandidate], expected_ov: Option<u32>) -> Vec<OverlapCandidate> {
    let mut clusters = Vec::new();
    let mut i = 0usize;
    while i < sorted.len() {
        let mut best = sorted[i];
        let mut last_ov = sorted[i].ov;
        i += 1;
        while i < sorted.len() && sorted[i].ov <= last_ov.saturating_add(CLUSTER_GAP) {
            let cand = sorted[i];
            last_ov = cand.ov;
            if is_better_in_cluster(cand, best, expected_ov) {
                best = cand;
            }
            i += 1;
        }
        clusters.push(best);
    }
    clusters
}

fn is_better_in_cluster(cand: OverlapCandidate, current: OverlapCandidate, expected_ov: Option<u32>) -> bool {
    if (cand.inf_diff - current.inf_diff).abs() > 0.05 {
        return cand.inf_diff < current.inf_diff;
    }
    if let Some(target) = expected_ov {
        let dc = cand.ov.abs_diff(target);
        let dcur = current.ov.abs_diff(target);
        if dc != dcur {
            return dc < dcur;
        }
    }
    cand.ov > current.ov
}

fn pick_best_from_slice<'a>(candidates: &[&'a OverlapCandidate]) -> &'a OverlapCandidate {
    let mut best = candidates[0];
    for &cand in &candidates[1..] {
        if cand.inf_diff + 0.05 < best.inf_diff || ((cand.inf_diff - best.inf_diff).abs() <= 0.05 && cand.ov > best.ov)
        {
            best = cand;
        }
    }
    best
}

fn sample_columns(width: u32) -> Vec<u32> {
    let step = (width / MAX_SAMPLE_COLS).max(1);
    let mut cols = Vec::new();
    let mut x = 0u32;
    while x < width {
        cols.push(x);
        x = x.saturating_add(step);
    }
    cols
}

fn canonical_pixel(rgba: &[u8], offset: usize) -> [u8; 4] {
    let a = rgba[offset + 3];
    if a == 0 {
        // Treat fully transparent pixels as identical regardless of hidden RGB.
        [0, 0, 0, 0]
    } else {
        [rgba[offset], rgba[offset + 1], rgba[offset + 2], a]
    }
}

fn pixel_diff(p1: [u8; 4], p2: [u8; 4]) -> u32 {
    if p1[3] == 0 && p2[3] == 0 {
        return 0;
    }
    u32::from(p1[0].abs_diff(p2[0]))
        + u32::from(p1[1].abs_diff(p2[1]))
        + u32::from(p1[2].abs_diff(p2[2]))
        + u32::from(p1[3].abs_diff(p2[3]))
}

fn pixel_close(p1: [u8; 4], p2: [u8; 4], tol: u8) -> bool {
    if p1[3] == 0 && p2[3] == 0 {
        return true;
    }
    p1[0].abs_diff(p2[0]) <= tol
        && p1[1].abs_diff(p2[1]) <= tol
        && p1[2].abs_diff(p2[2]) <= tol
        && p1[3].abs_diff(p2[3]) <= tol
}

fn row_diff_cols(a: &ScrollFrame, ya: u32, b: &ScrollFrame, yb: u32, cols: &[u32]) -> f64 {
    if cols.is_empty() {
        return 255.0;
    }
    let off_a = (ya as usize) * (a.width as usize) * 4;
    let off_b = (yb as usize) * (b.width as usize) * 4;
    let mut sum = 0u64;
    for &x in cols {
        let xa = off_a + (x as usize) * 4;
        let xb = off_b + (x as usize) * 4;
        let pa = canonical_pixel(&a.rgba, xa);
        let pb = canonical_pixel(&b.rgba, xb);
        sum += u64::from(pixel_diff(pa, pb));
    }
    (sum as f64) / ((cols.len() * 4) as f64)
}

fn row_is_uniform(frame: &ScrollFrame, y: u32, cols: &[u32]) -> bool {
    let Some(&first_x) = cols.first() else {
        return true;
    };
    let row_off = (y as usize) * (frame.width as usize) * 4;
    let first = canonical_pixel(&frame.rgba, row_off + (first_x as usize) * 4);
    for &x in &cols[1..] {
        let cur = canonical_pixel(&frame.rgba, row_off + (x as usize) * 4);
        if !pixel_close(first, cur, UNIFORM_TOLERANCE) {
            return false;
        }
    }
    true
}

fn sample_diff(a: &[[u8; 4]], b: &[[u8; 4]]) -> f64 {
    let len = a.len().min(b.len());
    if len == 0 {
        return 255.0;
    }
    let mut sum = 0u64;
    for (&pa, &pb) in a.iter().zip(b.iter()) {
        sum += u64::from(pixel_diff(pa, pb));
    }
    (sum as f64) / ((len * 4) as f64)
}

fn summarize_rows(frame: &ScrollFrame, start_y: u32, end_y: u32, cols: &[u32]) -> Vec<RowSummary> {
    let count = end_y.saturating_sub(start_y) as usize;
    let mut rows = Vec::with_capacity(count);
    for y in start_y..end_y {
        let row_off = (y as usize) * (frame.width as usize) * 4;
        let mut samples = Vec::with_capacity(cols.len());
        let mut uniform_color = None;
        let mut is_uniform = true;
        for &x in cols {
            let p = canonical_pixel(&frame.rgba, row_off + (x as usize) * 4);
            match uniform_color {
                None => uniform_color = Some(p),
                Some(first) if is_uniform && !pixel_close(first, p, UNIFORM_TOLERANCE) => {
                    is_uniform = false;
                }
                _ => {}
            }
            samples.push(p);
        }
        rows.push(RowSummary {
            samples,
            uniform_color: if is_uniform { uniform_color } else { None },
            in_flat_run: false,
        });
    }

    // Mark only interior rows of uniform runs as non-informative so edge
    // transitions (like a solid divider or bar boundary) still anchor matches.
    let len = rows.len();
    for y in 0..len {
        if let Some(c) = rows[y].uniform_color {
            let same_prev = y == 0
                || rows[y - 1]
                    .uniform_color
                    .is_some_and(|p| pixel_close(c, p, UNIFORM_TOLERANCE));
            let same_next = y + 1 == len
                || rows[y + 1]
                    .uniform_color
                    .is_some_and(|n| pixel_close(c, n, UNIFORM_TOLERANCE));
            rows[y].in_flat_run = same_prev && same_next;
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_pattern(content_y: u32, width: u32) -> Vec<u8> {
        let mut row = Vec::with_capacity((width as usize) * 4);
        let h = content_y.wrapping_mul(0x9E37_79B1);
        for x in 0..width {
            let mix = h ^ x.wrapping_mul(0x45D9_F3B7);
            let r = ((mix >> 16) & 0xFF) as u8;
            let g = ((mix >> 8) & 0xFF) as u8;
            let b = (mix & 0xFF) as u8;
            row.extend_from_slice(&[r, g, b, 255]);
        }
        row
    }

    fn dark_row_pattern(content_y: u32, width: u32) -> Vec<u8> {
        let mut row = Vec::with_capacity((width as usize) * 4);
        let h = content_y.wrapping_mul(0x9E37_79B1);
        for x in 0..width {
            let mix = h ^ x.wrapping_mul(0x27D4_EB2D);
            let r = 8 + (((mix >> 16) & 0x1F) as u8);
            let g = 10 + (((mix >> 8) & 0x1F) as u8);
            let b = 12 + ((mix & 0x1F) as u8);
            row.extend_from_slice(&[r, g, b, 255]);
        }
        row
    }

    fn header_row(y: u32, width: u32) -> Vec<u8> {
        let mut row = Vec::with_capacity((width as usize) * 4);
        for x in 0..width {
            let r = if (x + y) % 5 == 0 { 220 } else { 30 };
            let g = 50 + ((y * 7) % 100) as u8;
            let b = 180;
            row.extend_from_slice(&[r, g, b, 255]);
        }
        row
    }

    fn footer_row(y: u32, width: u32) -> Vec<u8> {
        let mut row = Vec::with_capacity((width as usize) * 4);
        for x in 0..width {
            let r = 40 + ((y * 9) % 80) as u8;
            let g = if (x + y) % 4 == 0 { 210 } else { 60 };
            let b = 90;
            row.extend_from_slice(&[r, g, b, 255]);
        }
        row
    }

    fn solid_row(width: u32, pixel: [u8; 4]) -> Vec<u8> {
        let mut row = Vec::with_capacity((width as usize) * 4);
        for _ in 0..width {
            row.extend_from_slice(&pixel);
        }
        row
    }

    fn build_frame(rows: &[Vec<u8>], width: u32, scroll_hint_px: Option<u32>) -> ScrollFrame {
        let mut rgba = Vec::with_capacity(rows.len() * (width as usize) * 4);
        for r in rows {
            rgba.extend_from_slice(r);
        }
        ScrollFrame {
            width,
            height: rows.len() as u32,
            rgba,
            scroll_hint_px,
        }
    }

    fn make_scrolled_with_chrome(
        width: u32,
        header_h: u32,
        footer_h: u32,
        body_h: u32,
        offsets: &[u32],
        with_hints: bool,
    ) -> (Vec<ScrollFrame>, Vec<u8>) {
        let total_content = offsets.last().copied().unwrap_or(0) + body_h;
        let mut expected = Vec::new();
        for y in 0..header_h {
            expected.extend_from_slice(&header_row(y, width));
        }
        for y in 0..total_content {
            expected.extend_from_slice(&row_pattern(y, width));
        }
        for y in 0..footer_h {
            expected.extend_from_slice(&footer_row(y, width));
        }

        let mut frames = Vec::new();
        for (idx, &off) in offsets.iter().enumerate() {
            let mut rows = Vec::new();
            for y in 0..header_h {
                rows.push(header_row(y, width));
            }
            for y in off..(off + body_h) {
                rows.push(row_pattern(y, width));
            }
            for y in 0..footer_h {
                rows.push(footer_row(y, width));
            }
            let hint = if with_hints && idx > 0 {
                Some(off - offsets[idx - 1])
            } else {
                None
            };
            frames.push(build_frame(&rows, width, hint));
        }
        (frames, expected)
    }

    #[test]
    fn fixed_header_does_not_lose_content_rows() {
        let width = 32;
        let (frames, expected) = make_scrolled_with_chrome(width, 16, 0, 84, &[0, 50, 100], false);
        assert_eq!(detect_fixed_header(&frames[0], &frames[1]), 16);
        assert_eq!(find_overlap(&frames[0], &frames[1], 16), (34, false));

        match join_scroll_frames(&frames) {
            ScrollOutcome::Joined {
                width: w,
                height: h,
                rgba,
                seam_offsets,
                uncertain,
            } => {
                assert_eq!(w, width);
                assert_eq!(h, 200);
                assert_eq!(rgba, expected);
                assert_eq!(seam_offsets, vec![100, 150]);
                assert!(uncertain.is_empty());
            }
            other => panic!("expected Joined, got {:?}", other),
        }
    }

    #[test]
    fn fixed_footer_is_preserved_cleanly_once() {
        let width = 32;
        let (frames, expected) = make_scrolled_with_chrome(width, 12, 14, 74, &[0, 44, 88], false);
        match join_scroll_frames(&frames) {
            ScrollOutcome::Joined {
                width: w,
                height: h,
                rgba,
                seam_offsets,
                uncertain,
            } => {
                assert_eq!(w, width);
                assert_eq!(h, 188);
                assert_eq!(rgba, expected);
                assert_eq!(seam_offsets, vec![86, 130]);
                assert!(uncertain.is_empty());
            }
            other => panic!("expected Joined, got {:?}", other),
        }
    }

    #[test]
    fn uniform_colored_fixed_footer_is_preserved_once() {
        let width = 24;
        let body_h = 60;
        let footer_h = 12;
        let mut expected = Vec::new();
        for y in 0..100 {
            expected.extend_from_slice(&row_pattern(y, width));
        }
        for _ in 0..footer_h {
            expected.extend_from_slice(&solid_row(width, [20, 40, 160, 255]));
        }

        let mut frames = Vec::new();
        for &off in &[0u32, 40u32] {
            let mut rows = Vec::new();
            for y in off..(off + body_h) {
                rows.push(row_pattern(y, width));
            }
            for _ in 0..footer_h {
                rows.push(solid_row(width, [20, 40, 160, 255]));
            }
            frames.push(build_frame(&rows, width, None));
        }

        match join_scroll_frames(&frames) {
            ScrollOutcome::Joined {
                height,
                rgba,
                uncertain,
                ..
            } => {
                assert_eq!(height, 112);
                assert_eq!(rgba, expected);
                assert!(uncertain.is_empty());
            }
            other => panic!("expected Joined, got {:?}", other),
        }
    }

    #[test]
    fn trailing_blank_margin_is_not_mistaken_for_fixed_footer() {
        let width = 24;
        let mut rows_a = Vec::new();
        for y in 0..40 {
            rows_a.push(row_pattern(y, width));
        }
        for _ in 0..10 {
            rows_a.push(solid_row(width, [255, 255, 255, 255]));
        }

        let mut rows_b = Vec::new();
        for y in 100..140 {
            rows_b.push(row_pattern(y, width));
        }
        for _ in 0..10 {
            rows_b.push(solid_row(width, [255, 255, 255, 255]));
        }

        let a = build_frame(&rows_a, width, None);
        let b = build_frame(&rows_b, width, Some(50));
        assert_eq!(detect_fixed_footer(&a, &b, 0), 0);
    }

    #[test]
    fn identical_repeated_rows_are_resolved_using_scroll_hint() {
        let width = 24;
        let period = 20u32;
        let frame_h = 100u32;
        let make_periodic = |hint: Option<u32>| {
            let mut rows = Vec::new();
            for y in 0..frame_h {
                rows.push(row_pattern(y % period, width));
            }
            build_frame(&rows, width, hint)
        };

        let a = make_periodic(None);
        let b_no_hint = make_periodic(None);
        let (_, unc_without_hint) = find_overlap(&a, &b_no_hint, 0);
        assert!(unc_without_hint);

        let b_scrolled_60 = make_periodic(Some(60));
        assert_eq!(find_overlap(&a, &b_scrolled_60, 0), (40, false));

        let b_scrolled_40 = make_periodic(Some(40));
        assert_eq!(find_overlap(&a, &b_scrolled_40, 0), (60, false));

        let b_full_jump = make_periodic(Some(100));
        assert_eq!(find_overlap(&a, &b_full_jump, 0), (0, false));
    }

    #[test]
    fn scroll_hint_equidistant_between_ties_stays_uncertain() {
        let width = 24;
        let period = 20u32;
        let frame_h = 100u32;
        let mut rows = Vec::new();
        for y in 0..frame_h {
            rows.push(row_pattern(y % period, width));
        }
        let a = build_frame(&rows, width, None);
        // Hint of 50 implies expected overlap 50, equidistant from 40 and 60.
        let b = build_frame(&rows, width, Some(50));
        let (ov, is_uncertain) = find_overlap(&a, &b, 0);
        assert!(ov == 40 || ov == 60);
        assert!(is_uncertain);
    }

    #[test]
    fn blank_gap_is_resolved_using_scroll_hint() {
        let width = 24;
        let white = [255, 255, 255, 255];
        let mut rows_a = Vec::new();
        for y in 0..30 {
            rows_a.push(row_pattern(y, width));
        }
        for _ in 0..70 {
            rows_a.push(solid_row(width, white));
        }

        let mut rows_b = Vec::new();
        for _ in 0..70 {
            rows_b.push(solid_row(width, white));
        }
        for y in 140..170 {
            rows_b.push(row_pattern(y, width));
        }

        let a = build_frame(&rows_a, width, None);
        let b_no_hint = build_frame(&rows_b, width, None);
        assert_eq!(find_overlap(&a, &b_no_hint, 0), (0, true));

        let b_with_hint = build_frame(&rows_b, width, Some(40));
        assert_eq!(find_overlap(&a, &b_with_hint, 0), (60, false));

        match join_scroll_frames(&[a, b_with_hint]) {
            ScrollOutcome::Joined {
                height,
                seam_offsets,
                uncertain,
                ..
            } => {
                assert_eq!(height, 140);
                assert_eq!(seam_offsets, vec![100]);
                assert!(uncertain.is_empty());
            }
            other => panic!("expected Joined, got {:?}", other),
        }
    }

    #[test]
    fn dark_frames_join_cleanly() {
        let width = 32;
        let mut rows_a = Vec::new();
        let mut rows_b = Vec::new();
        let mut expected = Vec::new();
        for y in 0..150 {
            expected.extend_from_slice(&dark_row_pattern(y, width));
        }
        for y in 0..90 {
            rows_a.push(dark_row_pattern(y, width));
        }
        for y in 60..150 {
            rows_b.push(dark_row_pattern(y, width));
        }
        let frames = vec![build_frame(&rows_a, width, None), build_frame(&rows_b, width, Some(60))];
        match join_scroll_frames(&frames) {
            ScrollOutcome::Joined {
                height,
                rgba,
                seam_offsets,
                uncertain,
                ..
            } => {
                assert_eq!(height, 150);
                assert_eq!(rgba, expected);
                assert_eq!(seam_offsets, vec![90]);
                assert!(uncertain.is_empty());
            }
            other => panic!("expected Joined, got {:?}", other),
        }
    }

    #[test]
    fn transparent_frames_join_cleanly() {
        let width: u32 = 20;
        let make_trans_row = |y: u32, hidden_rgb: [u8; 3]| -> Vec<u8> {
            let mut row = Vec::with_capacity((width as usize) * 4);
            for x in 0..width {
                if y % 3 == 0 {
                    row.extend_from_slice(&[hidden_rgb[0], hidden_rgb[1], hidden_rgb[2], 0]);
                } else {
                    let v = ((y.wrapping_mul(53) ^ x.wrapping_mul(17)) & 0xFF) as u8;
                    let alpha = 96 + ((y * 19) % 160) as u8;
                    row.extend_from_slice(&[v, v.wrapping_add(40), v.wrapping_add(90), alpha]);
                }
            }
            row
        };

        let mut rows_a = Vec::new();
        let mut rows_b = Vec::new();
        for y in 0..80 {
            rows_a.push(make_trans_row(y, [10, 20, 30]));
        }
        for y in 50..130 {
            // Different hidden RGB behind alpha == 0 must still match transparently.
            rows_b.push(make_trans_row(y, [240, 120, 60]));
        }

        let a = build_frame(&rows_a, width, None);
        let b = build_frame(&rows_b, width, Some(50));
        assert_eq!(find_overlap(&a, &b, 0), (30, false));

        match join_scroll_frames(&[a, b]) {
            ScrollOutcome::Joined {
                height,
                seam_offsets,
                uncertain,
                ..
            } => {
                assert_eq!(height, 130);
                assert_eq!(seam_offsets, vec![80]);
                assert!(uncertain.is_empty());
            }
            other => panic!("expected Joined, got {:?}", other),
        }
    }

    #[test]
    fn empty_frame_list_returns_failed() {
        assert!(matches!(join_scroll_frames(&[]), ScrollOutcome::Failed(_)));
    }

    #[test]
    fn single_frame_returns_single_part() {
        let width = 16;
        let rows: Vec<Vec<u8>> = (0..40).map(|y| row_pattern(y, width)).collect();
        let frame = build_frame(&rows, width, None);
        match join_scroll_frames(std::slice::from_ref(&frame)) {
            ScrollOutcome::SinglePart {
                width: w,
                height: h,
                rgba,
            } => {
                assert_eq!(w, width);
                assert_eq!(h, 40);
                assert_eq!(rgba, frame.rgba);
            }
            other => panic!("expected SinglePart, got {:?}", other),
        }
    }

    #[test]
    fn changing_width_returns_failed() {
        let a_rows: Vec<Vec<u8>> = (0..30).map(|y| row_pattern(y, 16)).collect();
        let b_rows: Vec<Vec<u8>> = (0..30).map(|y| row_pattern(y, 24)).collect();
        let a = build_frame(&a_rows, 16, None);
        let b = build_frame(&b_rows, 24, None);
        match join_scroll_frames(&[a, b]) {
            ScrollOutcome::Failed(msg) => {
                assert!(msg.contains("width"));
                assert!(msg.contains("24"));
                assert!(msg.contains("16"));
            }
            other => panic!("expected Failed, got {:?}", other),
        }
    }

    #[test]
    fn invalid_buffer_length_returns_failed() {
        let bad = ScrollFrame {
            width: 8,
            height: 8,
            rgba: vec![0; 10],
            scroll_hint_px: None,
        };
        assert!(matches!(join_scroll_frames(&[bad]), ScrollOutcome::Failed(_)));
    }

    #[test]
    fn duplicate_frame_adds_no_extra_rows_or_seams() {
        let width: u32 = 20;
        let rows: Vec<Vec<u8>> = (0..60).map(|y| row_pattern(y, width)).collect();
        let a = build_frame(&rows, width, None);
        let b = build_frame(&rows, width, Some(0));
        match join_scroll_frames(&[a.clone(), b]) {
            ScrollOutcome::Joined {
                height,
                rgba,
                seam_offsets,
                uncertain,
                ..
            } => {
                assert_eq!(height, 60);
                assert_eq!(rgba, a.rgba);
                assert!(seam_offsets.is_empty());
                assert!(uncertain.is_empty());
            }
            other => panic!("expected Joined, got {:?}", other),
        }
    }

    #[test]
    fn completely_different_frames_report_uncertain() {
        let width = 24;
        let a_rows: Vec<Vec<u8>> = (0..60).map(|y| row_pattern(y, width)).collect();
        let b_rows: Vec<Vec<u8>> = (5000..5060).map(|y| row_pattern(y, width)).collect();
        let a = build_frame(&a_rows, width, None);
        let b = build_frame(&b_rows, width, None);
        assert_eq!(find_overlap(&a, &b, 0), (0, true));
        match join_scroll_frames(&[a, b]) {
            ScrollOutcome::Joined {
                height,
                seam_offsets,
                uncertain,
                ..
            } => {
                assert_eq!(height, 120);
                assert_eq!(seam_offsets, vec![60]);
                assert_eq!(uncertain, vec![60]);
            }
            other => panic!("expected Joined, got {:?}", other),
        }
    }

    #[test]
    fn very_long_join_stops_cleanly_at_max_scroll_height() {
        let width = 8;
        let frame_h = 1_500u32;
        let step = 1_200u32;
        let frame_count = 30u32;
        let mut frames = Vec::with_capacity(frame_count as usize);
        for i in 0..frame_count {
            let start = i * step;
            let mut rows = Vec::with_capacity(frame_h as usize);
            for y in start..(start + frame_h) {
                rows.push(row_pattern(y, width));
            }
            let hint = if i > 0 { Some(step) } else { None };
            frames.push(build_frame(&rows, width, hint));
        }

        match join_scroll_frames(&frames) {
            ScrollOutcome::Joined {
                width: w,
                height: h,
                rgba,
                uncertain,
                ..
            } => {
                assert_eq!(w, width);
                assert_eq!(h, MAX_SCROLL_HEIGHT);
                assert_eq!(rgba.len(), (width as usize) * (MAX_SCROLL_HEIGHT as usize) * 4);
                assert!(uncertain.is_empty());
                assert_eq!(&rgba[0..(width as usize) * 4], &row_pattern(0, width)[..]);
                let last_off = ((MAX_SCROLL_HEIGHT - 1) as usize) * (width as usize) * 4;
                assert_eq!(
                    &rgba[last_off..last_off + (width as usize) * 4],
                    &row_pattern(MAX_SCROLL_HEIGHT - 1, width)[..]
                );
            }
            other => panic!("expected Joined, got {:?}", other),
        }
    }

    #[test]
    fn fixed_header_detection_ignores_identical_frames_and_tiny_borders() {
        let width = 16;
        let rows: Vec<Vec<u8>> = (0..50).map(|y| row_pattern(y, width)).collect();
        let a = build_frame(&rows, width, None);
        let b = build_frame(&rows, width, None);
        assert_eq!(detect_fixed_header(&a, &b), 0);

        let mut border_a = rows.clone();
        let mut border_b: Vec<Vec<u8>> = (100..150).map(|y| row_pattern(y, width)).collect();
        for y in 0..3 {
            border_a[y] = header_row(y as u32, width);
            border_b[y] = header_row(y as u32, width);
        }
        assert_eq!(
            detect_fixed_header(
                &build_frame(&border_a, width, None),
                &build_frame(&border_b, width, None)
            ),
            0
        );
    }

    #[test]
    fn wayland_and_refused_permission_return_guided_mode() {
        assert_eq!(scroll_mode_for(false, true), "auto");
        assert_eq!(scroll_mode_for(true, true), "guided");
        assert_eq!(scroll_mode_for(false, false), "guided");
        assert_eq!(scroll_mode_for(true, false), "guided");
    }
}
