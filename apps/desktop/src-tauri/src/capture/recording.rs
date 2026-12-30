//! Shared cross-platform helpers for screen recording timing, audio mixing,
//! shortcut-only key overlays, fragment crash recovery and platform limits.

/// Default length of one sealed fragmented-MP4 segment.
pub const DEFAULT_FRAGMENT_MS: u64 = 1_000;

/// Maximum width used on Linux before a 4K speed test passes.
pub const MAX_LINUX_DEFAULT_WIDTH: u32 = 1_920;

/// Maximum height used on Linux before a 4K speed test passes.
pub const MAX_LINUX_DEFAULT_HEIGHT: u32 = 1_080;

/// Minimum measured 4K capture speed required before Linux enables 4K recording.
pub const LINUX_4K_MIN_FPS: f64 = 30.0;

/// Upper bound on audio/video lost in a forced end when using one-second fragments.
pub const MAX_RECOVERABLE_LOSS_MS: u64 = 2_000;

const MAX_SHORTCUT_LABEL_CHARS: usize = 64;

/// Monotonic presentation-timestamp clock with gap-free pause and resume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameClock {
    pub started_ms: u64,
    pub paused_total_ms: u64,
    pub paused_at_ms: Option<u64>,
    pub dropped_frames: u64,
    pub last_pts_ms: Option<u64>,
    pub fragment_ms: u64,
}

impl Default for FrameClock {
    fn default() -> Self {
        Self::new(0)
    }
}

impl FrameClock {
    /// Creates a clock starting at `started_ms` with one-second fragments.
    pub fn new(started_ms: u64) -> Self {
        Self {
            started_ms,
            paused_total_ms: 0,
            paused_at_ms: None,
            dropped_frames: 0,
            last_pts_ms: None,
            fragment_ms: DEFAULT_FRAGMENT_MS,
        }
    }

    /// Creates a clock with a custom fragment length, clamped to at least 1 ms.
    pub fn with_fragment_ms(started_ms: u64, fragment_ms: u64) -> Self {
        Self {
            fragment_ms: fragment_ms.max(1),
            ..Self::new(started_ms)
        }
    }

    /// Enters the paused state. Calling this again while already paused keeps the original start.
    pub fn pause(&mut self, at_ms: u64) {
        if self.paused_at_ms.is_none() {
            self.paused_at_ms = Some(at_ms.max(self.started_ms));
        }
    }

    /// Leaves the paused state and adds the elapsed pause span so timestamps resume without a gap.
    pub fn resume(&mut self, at_ms: u64) {
        if let Some(paused_at) = self.paused_at_ms.take() {
            let paused_span = at_ms.saturating_sub(paused_at);
            self.paused_total_ms = self.paused_total_ms.saturating_add(paused_span);
        }
    }

    /// Returns the next strictly monotonic timestamp in ms, or `None` while paused.
    pub fn next_pts(&mut self, raw_ms: u64) -> Option<u64> {
        if self.paused_at_ms.is_some() {
            return None;
        }
        let elapsed = raw_ms
            .saturating_sub(self.started_ms)
            .saturating_sub(self.paused_total_ms);
        // Keep timestamps strictly increasing even when two frames share a millisecond or the clock jumps back.
        let pts = match self.last_pts_ms {
            Some(prev) if elapsed <= prev => prev.saturating_add(1),
            _ => elapsed,
        };
        self.last_pts_ms = Some(pts);
        Some(pts)
    }

    /// Records a frame dropped due to backpressure or encoding lag.
    pub fn record_dropped(&mut self) {
        self.dropped_frames = self.dropped_frames.saturating_add(1);
    }

    /// Returns `true` when `pts_ms` has crossed into a new fragment boundary.
    pub fn should_roll_fragment(&self, pts_ms: u64, last_frag_ms: u64) -> bool {
        if self.fragment_ms == 0 {
            return false;
        }
        pts_ms.saturating_sub(last_frag_ms) >= self.fragment_ms
    }
}

/// Returns preferred video encoder tiers: hardware first when available, then software fallback.
pub fn encoder_order(has_hardware: bool) -> &'static [&'static str] {
    if has_hardware {
        &["hardware", "software"]
    } else {
        &["software"]
    }
}

/// Caps Linux capture resolution at 1080p unless a 4K speed test measured at least 30 fps.
pub fn choose_linux_resolution(src_w: u32, src_h: u32, measured_fps_4k: Option<f64>) -> (u32, u32) {
    if src_w == 0 || src_h == 0 {
        return (0, 0);
    }
    let four_k_ok = match measured_fps_4k {
        Some(fps) => fps.is_finite() && fps >= LINUX_4K_MIN_FPS,
        None => false,
    };
    if four_k_ok || (src_w <= MAX_LINUX_DEFAULT_WIDTH && src_h <= MAX_LINUX_DEFAULT_HEIGHT) {
        return (src_w, src_h);
    }
    let scale = (MAX_LINUX_DEFAULT_WIDTH as f64 / src_w as f64).min(MAX_LINUX_DEFAULT_HEIGHT as f64 / src_h as f64);
    let raw_w = (src_w as f64 * scale).round() as u32;
    let raw_h = (src_h as f64 * scale).round() as u32;
    // Keep even dimensions so YUV 4:2:0 encoders accept the frame without padding artifacts.
    let w = (raw_w & !1).clamp(2, MAX_LINUX_DEFAULT_WIDTH);
    let h = (raw_h & !1).clamp(2, MAX_LINUX_DEFAULT_HEIGHT);
    (w, h)
}

/// Chooses a faster x264 preset when Linux screen capture lags behind target or camera frame rate.
pub fn choose_linux_x264_preset(screen_fps: f64, camera_fps: f64) -> &'static str {
    if !screen_fps.is_finite() || screen_fps < 15.0 {
        return "ultrafast";
    }
    let has_camera = camera_fps.is_finite() && camera_fps > 0.0;
    if has_camera && screen_fps < camera_fps * 0.6 {
        return "ultrafast";
    }
    if screen_fps < 24.0 || (has_camera && screen_fps < camera_fps * 0.85) {
        return "superfast";
    }
    "veryfast"
}

fn sanitize_sample(sample: f32) -> f32 {
    if sample.is_finite() {
        sample
    } else {
        0.0
    }
}

/// Appends silence when loopback audio delivers fewer frames than expected so audio never drifts ahead.
pub fn fill_loopback_silence(chunks: &mut Vec<f32>, expected_frames: usize) {
    let missing = expected_frames.saturating_sub(chunks.len());
    if missing == 0 {
        return;
    }
    if chunks.try_reserve(missing).is_ok() {
        chunks.resize(expected_frames, 0.0);
    }
}

/// Mixes microphone and system audio with soft clipping into one main track.
pub fn mix_audio_tracks(mic: &[f32], system: &[f32], mic_gain: f32, sys_gain: f32) -> Vec<f32> {
    let len = mic.len().max(system.len());
    let mic_g = sanitize_sample(mic_gain);
    let sys_g = sanitize_sample(sys_gain);
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        let m = mic.get(i).copied().map_or(0.0, sanitize_sample);
        let s = system.get(i).copied().map_or(0.0, sanitize_sample);
        // Hyperbolic tangent keeps peaks smoothly inside [-1.0, 1.0] instead of hard clipping.
        out.push((m * mic_g + s * sys_g).tanh());
    }
    out
}

/// Resamples mono float audio between device sample rates using linear interpolation.
pub fn resample_linear(samples: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if samples.is_empty() || from_rate == 0 || to_rate == 0 {
        return Vec::new();
    }
    if from_rate == to_rate {
        return samples.iter().copied().map(sanitize_sample).collect();
    }
    let ratio = to_rate as f64 / from_rate as f64;
    let out_len = (samples.len() as f64 * ratio).round().max(1.0) as usize;
    let mut out = Vec::new();
    if out.try_reserve_exact(out_len).is_err() {
        return Vec::new();
    }
    let step = from_rate as f64 / to_rate as f64;
    let last = samples.len() - 1;
    for i in 0..out_len {
        let pos = i as f64 * step;
        let idx = (pos.floor() as usize).min(last);
        let next = (idx + 1).min(last);
        let frac = (pos - idx as f64).clamp(0.0, 1.0) as f32;
        let a = sanitize_sample(samples[idx]);
        let b = sanitize_sample(samples[next]);
        out.push(a + (b - a) * frac);
    }
    out
}

fn is_allowed_named_key(key: &str) -> bool {
    matches!(
        key,
        "Enter"
            | "Escape"
            | "Tab"
            | "Backspace"
            | "Space"
            | "ArrowUp"
            | "ArrowDown"
            | "ArrowLeft"
            | "ArrowRight"
            | "F1"
            | "F2"
            | "F3"
            | "F4"
            | "F5"
            | "F6"
            | "F7"
            | "F8"
            | "F9"
            | "F10"
            | "F11"
            | "F12"
    )
}

/// Filters key events so overlays only show modifier shortcuts or named navigation/action keys.
///
/// Always returns `None` while a password field is active or for plain typed characters.
pub fn allowed_key_overlay(key: &str, has_modifier: bool, is_password_field: bool) -> Option<String> {
    if is_password_field {
        return None;
    }
    let trimmed = key.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return None;
    }
    if has_modifier {
        if trimmed.chars().count() > MAX_SHORTCUT_LABEL_CHARS {
            return None;
        }
        return Some(trimmed.to_string());
    }
    if is_allowed_named_key(trimmed) {
        Some(trimmed.to_string())
    } else {
        None
    }
}

/// Tracks sealed fragmented-MP4 media and unsealed trailing bytes awaiting the next commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FragmentLedger {
    pub fragment_ms: u64,
    pub sealed_ms: u64,
    pub pending_ms: u64,
}

impl FragmentLedger {
    /// Creates an empty ledger with the given fragment size (clamped to at least 1 ms).
    pub fn new(fragment_ms: u64) -> Self {
        Self {
            fragment_ms: fragment_ms.max(1),
            sealed_ms: 0,
            pending_ms: 0,
        }
    }

    /// Advances media time and seals every completed fragment boundary.
    pub fn advance(&mut self, elapsed_ms: u64) {
        if self.fragment_ms == 0 {
            self.pending_ms = self.pending_ms.saturating_add(elapsed_ms);
            return;
        }
        let total_pending = self.pending_ms.saturating_add(elapsed_ms);
        let newly_sealed = (total_pending / self.fragment_ms).saturating_mul(self.fragment_ms);
        self.sealed_ms = self.sealed_ms.saturating_add(newly_sealed);
        self.pending_ms = total_pending % self.fragment_ms;
    }

    /// Returns `(recoverable_ms, lost_ms)` if the recorder terminates immediately.
    pub fn force_end(&self) -> (u64, u64) {
        (self.sealed_ms, self.pending_ms)
    }
}

/// Simulates a forced termination at `crash_at_ms` during a recording of `duration_ms`.
///
/// Returns `(recoverable_ms, lost_ms)`. With one-second fragments, `lost_ms` is always under 1,000 ms.
pub fn simulate_forced_end(duration_ms: u64, fragment_ms: u64, crash_at_ms: u64) -> (u64, u64) {
    let clamped_crash = crash_at_ms.min(duration_ms);
    if fragment_ms == 0 {
        return (0, clamped_crash);
    }
    let mut ledger = FragmentLedger::new(fragment_ms);
    ledger.advance(clamped_crash);
    ledger.force_end()
}

/// Honest note explaining why click-driven features are unavailable from other apps on Wayland.
pub fn wayland_click_note() -> &'static str {
    "Wayland does not share clicks from other programs, so automatic zoom and click highlights are off."
}

/// Checks whether the macOS version meets ScreenCaptureKit minimums (12.3+ video, 13.0+ system audio).
pub fn mac_min_os_ok(major: u32, minor: u32, for_system_audio: bool) -> bool {
    if for_system_audio {
        major >= 13
    } else {
        major > 12 || (major == 12 && minor >= 3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_clock_pauses_and_resumes_without_a_gap() {
        let mut clock = FrameClock::new(1_000);
        assert_eq!(clock.fragment_ms, DEFAULT_FRAGMENT_MS);
        assert_eq!(clock.next_pts(1_000), Some(0));
        assert_eq!(clock.next_pts(1_033), Some(33));

        clock.pause(1_050);
        // Repeated pause calls must not push back the original pause start.
        clock.pause(2_000);
        assert_eq!(clock.next_pts(2_500), None);
        assert_eq!(clock.next_pts(5_000), None);

        clock.resume(5_050);
        assert_eq!(clock.paused_total_ms, 4_000);
        assert_eq!(clock.next_pts(5_050), Some(50));
        assert_eq!(clock.next_pts(5_083), Some(83));

        // Second pause accumulates onto the first.
        clock.pause(5_100);
        clock.resume(6_100);
        assert_eq!(clock.paused_total_ms, 5_000);
        assert_eq!(clock.next_pts(6_100), Some(100));
    }

    #[test]
    fn frame_clock_stays_strictly_monotonic_on_equal_or_backward_timestamps() {
        let mut clock = FrameClock::new(500);
        let p0 = clock.next_pts(500).unwrap();
        let p1 = clock.next_pts(500).unwrap();
        let p2 = clock.next_pts(490).unwrap();
        let p3 = clock.next_pts(510).unwrap();
        assert!(p0 < p1 && p1 < p2 && p2 < p3);
        assert_eq!((p0, p1, p2, p3), (0, 1, 2, 10));
    }

    #[test]
    fn frame_clock_handles_resume_without_pause_and_skewed_times() {
        let mut clock = FrameClock::new(100);
        clock.resume(200);
        assert_eq!(clock.paused_total_ms, 0);

        clock.pause(50);
        assert_eq!(clock.paused_at_ms, Some(100));
        clock.resume(80);
        assert_eq!(clock.paused_total_ms, 0);
        assert_eq!(clock.next_pts(150), Some(50));
    }

    #[test]
    fn frame_clock_tracks_dropped_frames_and_fragment_rollover() {
        let mut clock = FrameClock::with_fragment_ms(0, 1_000);
        assert_eq!(clock.dropped_frames, 0);
        clock.record_dropped();
        clock.record_dropped();
        assert_eq!(clock.dropped_frames, 2);

        assert!(!clock.should_roll_fragment(0, 0));
        assert!(!clock.should_roll_fragment(999, 0));
        assert!(clock.should_roll_fragment(1_000, 0));
        assert!(clock.should_roll_fragment(2_500, 1_000));
        assert!(!clock.should_roll_fragment(1_999, 1_000));

        clock.fragment_ms = 0;
        assert!(!clock.should_roll_fragment(5_000, 0));
    }

    #[test]
    fn encoder_order_prefers_hardware_then_software_fallback() {
        let hw = encoder_order(true);
        assert_eq!(hw, ["hardware", "software"]);
        let sw = encoder_order(false);
        assert_eq!(sw, ["software"]);
    }

    #[test]
    fn linux_resolution_caps_at_1080p_until_4k_speed_test_passes() {
        assert_eq!(choose_linux_resolution(0, 0, None), (0, 0));
        assert_eq!(choose_linux_resolution(1_280, 720, None), (1_280, 720));
        assert_eq!(choose_linux_resolution(1_920, 1_080, None), (1_920, 1_080));
        assert_eq!(choose_linux_resolution(3_840, 2_160, None), (1_920, 1_080));
        assert_eq!(choose_linux_resolution(3_840, 2_160, Some(29.9)), (1_920, 1_080));
        assert_eq!(choose_linux_resolution(3_840, 2_160, Some(f64::NAN)), (1_920, 1_080));
        assert_eq!(
            choose_linux_resolution(3_840, 2_160, Some(f64::INFINITY)),
            (1_920, 1_080)
        );
        assert_eq!(choose_linux_resolution(3_840, 2_160, Some(30.0)), (3_840, 2_160));
        assert_eq!(choose_linux_resolution(3_840, 2_160, Some(45.5)), (3_840, 2_160));

        // Ultrawide and portrait sources stay within 1920x1080 with even dimensions.
        let (uw, uh) = choose_linux_resolution(3_440, 1_440, None);
        assert!(uw <= 1_920 && uh <= 1_080 && uw % 2 == 0 && uh % 2 == 0);
        let (pw, ph) = choose_linux_resolution(2_160, 3_840, None);
        assert!(pw <= 1_920 && ph <= 1_080 && pw % 2 == 0 && ph % 2 == 0);
    }

    #[test]
    fn linux_x264_preset_picks_faster_modes_when_screen_lags() {
        assert_eq!(choose_linux_x264_preset(30.0, 30.0), "veryfast");
        assert_eq!(choose_linux_x264_preset(60.0, 30.0), "veryfast");
        assert_eq!(choose_linux_x264_preset(25.0, 0.0), "veryfast");
        assert_eq!(choose_linux_x264_preset(22.0, 30.0), "superfast");
        assert_eq!(choose_linux_x264_preset(24.0, 30.0), "superfast");
        assert_eq!(choose_linux_x264_preset(12.0, 30.0), "ultrafast");
        assert_eq!(choose_linux_x264_preset(18.0, 60.0), "ultrafast");
        assert_eq!(choose_linux_x264_preset(f64::NAN, 30.0), "ultrafast");
    }

    #[test]
    fn fill_loopback_silence_pads_only_missing_frames() {
        let mut buf = vec![0.25, -0.5];
        fill_loopback_silence(&mut buf, 5);
        assert_eq!(buf, vec![0.25, -0.5, 0.0, 0.0, 0.0]);

        // Never truncates when the buffer already exceeds expected_frames.
        fill_loopback_silence(&mut buf, 3);
        assert_eq!(buf, vec![0.25, -0.5, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn mix_audio_tracks_soft_clips_and_sanitizes_inputs() {
        let mixed = mix_audio_tracks(&[0.0, 0.9, -0.9, f32::NAN], &[0.0, 0.9, -0.9], 1.0, 1.0);
        assert_eq!(mixed.len(), 4);
        assert_eq!(mixed[0], 0.0);
        assert!(mixed[1] > 0.9 && mixed[1] < 1.0);
        assert!(mixed[2] < -0.9 && mixed[2] > -1.0);
        assert_eq!(mixed[3], 0.0);

        let muted = mix_audio_tracks(&[1.0, 1.0], &[1.0, 1.0], 0.0, f32::INFINITY);
        assert_eq!(muted, vec![0.0, 0.0]);
    }

    #[test]
    fn resample_linear_handles_mismatched_and_edge_sample_rates() {
        assert!(resample_linear(&[], 44_100, 48_000).is_empty());
        assert!(resample_linear(&[0.5, 0.2], 0, 48_000).is_empty());
        assert!(resample_linear(&[0.5, 0.2], 44_100, 0).is_empty());

        let same = resample_linear(&[0.1, -0.2, f32::NAN], 48_000, 48_000);
        assert_eq!(same, vec![0.1, -0.2, 0.0]);

        let up = resample_linear(&[0.0, 1.0], 16_000, 48_000);
        assert_eq!(up.len(), 6);
        assert_eq!(up[0], 0.0);
        assert!((up[5] - 1.0).abs() < 1e-6);

        let up_44_to_48 = resample_linear(&vec![0.25; 44_100], 44_100, 48_000);
        assert_eq!(up_44_to_48.len(), 48_000);
        assert!(up_44_to_48.iter().all(|&s| (s - 0.25).abs() < 1e-6));

        let down_48_to_44 = resample_linear(&vec![-0.5; 48_000], 48_000, 44_100);
        assert_eq!(down_48_to_44.len(), 44_100);
        assert!(down_48_to_44.iter().all(|&s| (s + 0.5).abs() < 1e-6));
    }

    #[test]
    fn allowed_key_overlay_blocks_passwords_and_plain_text() {
        assert_eq!(allowed_key_overlay("Ctrl+C", true, true), None);
        assert_eq!(allowed_key_overlay("Enter", false, true), None);

        for plain in ["a", "Z", "0", "9", "@", "!", " ", "", "password", "F0", "F13"] {
            assert_eq!(allowed_key_overlay(plain, false, false), None, "plain key {plain:?}");
        }

        for named in [
            "Enter",
            "Escape",
            "Tab",
            "Backspace",
            "Space",
            "ArrowUp",
            "ArrowDown",
            "ArrowLeft",
            "ArrowRight",
            "F1",
            "F2",
            "F3",
            "F4",
            "F5",
            "F6",
            "F7",
            "F8",
            "F9",
            "F10",
            "F11",
            "F12",
        ] {
            assert_eq!(allowed_key_overlay(named, false, false), Some(named.to_string()));
        }

        assert_eq!(allowed_key_overlay("Cmd+K", true, false), Some("Cmd+K".to_string()));
        assert_eq!(
            allowed_key_overlay("Ctrl+Shift+P", true, false),
            Some("Ctrl+Shift+P".to_string())
        );
        assert_eq!(allowed_key_overlay("Ctrl+\nX", true, false), None);
        assert_eq!(allowed_key_overlay(&"A".repeat(65), true, false), None);
    }

    #[test]
    fn simulate_forced_end_clamps_and_seals_fragments() {
        assert_eq!(simulate_forced_end(10_000, 1_000, 0), (0, 0));
        assert_eq!(simulate_forced_end(10_000, 1_000, 999), (0, 999));
        assert_eq!(simulate_forced_end(10_000, 1_000, 1_000), (1_000, 0));
        assert_eq!(simulate_forced_end(10_000, 1_000, 7_345), (7_000, 345));
        assert_eq!(simulate_forced_end(5_500, 1_000, 9_999), (5_000, 500));
        assert_eq!(simulate_forced_end(5_500, 0, 2_200), (0, 2_200));

        let mut ledger = FragmentLedger::new(1_000);
        ledger.advance(450);
        assert_eq!(ledger.force_end(), (0, 450));
        ledger.advance(750);
        assert_eq!(ledger.force_end(), (1_000, 200));
        ledger.advance(2_800);
        assert_eq!(ledger.force_end(), (4_000, 0));
    }

    #[test]
    fn fifty_forced_ends_lose_at_most_two_seconds() {
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next_u64 = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };

        for run in 0..50 {
            let duration_ms = 500 + (next_u64() % 3_600_000);
            let crash_at_ms = next_u64() % (duration_ms + 250);
            let clamped = crash_at_ms.min(duration_ms);
            const { assert!(DEFAULT_FRAGMENT_MS <= MAX_RECOVERABLE_LOSS_MS) };
            let (recoverable_ms, lost_ms) = simulate_forced_end(duration_ms, DEFAULT_FRAGMENT_MS, crash_at_ms);

            assert_eq!(
                recoverable_ms + lost_ms,
                clamped,
                "run {run}: recoverable + lost must equal clamped crash time"
            );
            assert!(
                recoverable_ms <= clamped,
                "run {run}: recoverable prefix must stay within recording length"
            );
            assert!(
                lost_ms < DEFAULT_FRAGMENT_MS,
                "run {run}: lost {lost_ms} ms exceeded fragment bound"
            );
        }
    }

    #[test]
    fn platform_notes_and_macos_minimums_are_honest() {
        let note = wayland_click_note().to_ascii_lowercase();
        assert!(note.contains("wayland"));
        assert!(note.contains("click"));
        assert!(note.contains("other programs"));

        assert!(!mac_min_os_ok(11, 7, false));
        assert!(!mac_min_os_ok(12, 2, false));
        assert!(mac_min_os_ok(12, 3, false));
        assert!(mac_min_os_ok(12, 7, false));
        assert!(mac_min_os_ok(13, 0, false));

        assert!(!mac_min_os_ok(12, 3, true));
        assert!(!mac_min_os_ok(12, 7, true));
        assert!(mac_min_os_ok(13, 0, true));
        assert!(mac_min_os_ok(15, 2, true));
    }
}
