//! Guide step recording from pointer clicks and manual shortcuts.
//!
//! Typed text, keystrokes, clipboard content, passwords, and file paths are
//! intentionally excluded from the recorded model.

use serde::{Deserialize, Serialize};

pub const MAX_STEPS: usize = 200;
pub const DOUBLE_CLICK_MS: u64 = 500;
pub const DOUBLE_CLICK_RADIUS_PX: f64 = 12.0;

const HEADING_PREFIX: &str = "Click ";
const MAX_HEADING_CHARS: usize = 80;

#[derive(Debug, Clone, PartialEq)]
pub struct ClickEvent {
    pub x: f64,
    pub y: f64,
    pub at_ms: u64,
    pub element_name: Option<String>,
    pub is_password_field: bool,
    pub manual_shortcut: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuideStep {
    pub index: usize,
    pub heading: String,
    pub x: f64,
    pub y: f64,
    pub at_ms: u64,
    pub has_picture: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StepOutcome {
    Added(GuideStep),
    MergedDoubleClick,
    SkippedPassword,
    Paused,
    LimitReached,
    InvalidInput,
}

/// Builds a short, safe heading for a recorded step.
///
/// Control names from accessibility APIs are only used when allowed, stripped
/// of control characters, collapsed, and capped so the full heading stays
/// within 80 characters.
pub fn heading_for(index: usize, element_name: Option<&str>, allow_accessibility: bool) -> String {
    if allow_accessibility {
        if let Some(raw) = element_name {
            let cleaned = raw
                .chars()
                .filter(|c| !c.is_control())
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if !cleaned.is_empty() {
                let max_name_chars = MAX_HEADING_CHARS.saturating_sub(HEADING_PREFIX.len());
                let capped: String = cleaned.chars().take(max_name_chars).collect();
                let trimmed = capped.trim_end();
                if !trimmed.is_empty() {
                    return format!("{HEADING_PREFIX}{trimmed}");
                }
            }
        }
    }
    format!("Step {index}")
}

/// Records guide steps without storing typed text, keystrokes, or clipboard data.
#[derive(Debug, Clone)]
pub struct GuideRecorder {
    allow_accessibility: bool,
    paused: bool,
    steps: Vec<GuideStep>,
}

impl GuideRecorder {
    pub fn new(allow_accessibility: bool) -> Self {
        Self {
            allow_accessibility,
            paused: false,
            steps: Vec::new(),
        }
    }

    pub fn pause(&mut self, on: bool) {
        self.paused = on;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    pub fn steps(&self) -> &[GuideStep] {
        &self.steps
    }

    pub fn record_click(&mut self, ev: ClickEvent) -> StepOutcome {
        if !ev.x.is_finite() || !ev.y.is_finite() {
            return StepOutcome::InvalidInput;
        }
        if self.paused {
            return StepOutcome::Paused;
        }
        if ev.is_password_field {
            return StepOutcome::SkippedPassword;
        }
        if !ev.manual_shortcut && self.is_double_click(&ev) {
            return StepOutcome::MergedDoubleClick;
        }
        if self.steps.len() >= MAX_STEPS {
            return StepOutcome::LimitReached;
        }

        let index = self.steps.len() + 1;
        let heading = heading_for(index, ev.element_name.as_deref(), self.allow_accessibility);
        let step = GuideStep {
            index,
            heading,
            x: ev.x,
            y: ev.y,
            at_ms: ev.at_ms,
            has_picture: true,
        };
        self.steps.push(step.clone());
        StepOutcome::Added(step)
    }

    fn is_double_click(&self, ev: &ClickEvent) -> bool {
        let Some(prev) = self.steps.last() else {
            return false;
        };
        let Some(elapsed) = ev.at_ms.checked_sub(prev.at_ms) else {
            return false;
        };
        if elapsed > DOUBLE_CLICK_MS {
            return false;
        }
        // `hypot` avoids overflow on huge finite coordinates.
        (ev.x - prev.x).hypot(ev.y - prev.y) <= DOUBLE_CLICK_RADIUS_PX
    }
}

/// Plain guidance shown when automatic click or control detection is limited.
pub fn platform_accessibility_hint() -> &'static str {
    if cfg!(target_os = "macos") {
        "Clicks and control names cannot be seen without Accessibility permission. \
         Use the manual shortcut to add a step whenever automatic capture misses one."
    } else if cfg!(target_os = "windows") {
        "Clicks and control names cannot be seen inside apps running with higher \
         permissions or windows that do not share control labels. Use the manual \
         shortcut to add a step whenever automatic capture misses one."
    } else {
        "Clicks and control names may not be visible on Wayland or in apps that restrict \
         accessibility access. Use the manual shortcut to add a step whenever automatic \
         capture misses one."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(x: f64, y: f64, at_ms: u64) -> ClickEvent {
        ClickEvent {
            x,
            y,
            at_ms,
            element_name: None,
            is_password_field: false,
            manual_shortcut: false,
        }
    }

    #[test]
    fn ten_distinct_clicks_receive_sequential_step_headings() {
        let mut recorder = GuideRecorder::new(false);
        for i in 0..10 {
            let outcome = recorder.record_click(click(i as f64 * 100.0, 50.0, i * 1_000));
            match outcome {
                StepOutcome::Added(step) => {
                    assert_eq!(step.index, i as usize + 1);
                    assert_eq!(step.heading, format!("Step {}", i + 1));
                    assert!(step.has_picture);
                }
                other => panic!("expected step to be added, got {other:?}"),
            }
        }
        assert_eq!(recorder.len(), 10);
        assert!(!recorder.is_empty());
        let headings: Vec<&str> = recorder.steps().iter().map(|s| s.heading.as_str()).collect();
        assert_eq!(
            headings,
            vec!["Step 1", "Step 2", "Step 3", "Step 4", "Step 5", "Step 6", "Step 7", "Step 8", "Step 9", "Step 10",]
        );
    }

    #[test]
    fn accessibility_element_name_is_used_when_allowed_and_sanitized() {
        assert_eq!(heading_for(1, Some("Save"), true), "Click Save");
        assert_eq!(
            heading_for(2, Some("  Save \n\t\x00Changes  "), true),
            "Click Save Changes"
        );
        let long_name = "a".repeat(200);
        let capped = heading_for(3, Some(&long_name), true);
        assert!(capped.starts_with("Click "));
        assert_eq!(capped.chars().count(), 80);
    }

    #[test]
    fn heading_falls_back_to_step_number_when_disallowed_or_empty() {
        assert_eq!(heading_for(4, Some("Save"), false), "Step 4");
        assert_eq!(heading_for(5, None, true), "Step 5");
        assert_eq!(heading_for(6, Some(""), true), "Step 6");
        assert_eq!(heading_for(7, Some("   \t\n\x07  "), true), "Step 7");
    }

    #[test]
    fn double_click_within_time_and_radius_merges_into_one_step() {
        let mut recorder = GuideRecorder::new(false);
        assert!(matches!(
            recorder.record_click(click(100.0, 200.0, 1_000)),
            StepOutcome::Added(_)
        ));
        assert_eq!(
            recorder.record_click(click(106.0, 208.0, 1_500)),
            StepOutcome::MergedDoubleClick
        );
        assert_eq!(recorder.len(), 1);
    }

    #[test]
    fn clicks_too_far_apart_in_time_or_distance_create_two_steps() {
        let mut recorder = GuideRecorder::new(false);
        assert!(matches!(
            recorder.record_click(click(100.0, 200.0, 1_000)),
            StepOutcome::Added(_)
        ));
        // Same spot, just over 500 ms later.
        assert!(matches!(
            recorder.record_click(click(100.0, 200.0, 1_501)),
            StepOutcome::Added(_)
        ));
        // Same instant, beyond 12 px radius.
        assert!(matches!(
            recorder.record_click(click(113.0, 200.0, 1_501)),
            StepOutcome::Added(_)
        ));
        assert_eq!(recorder.len(), 3);
    }

    #[test]
    fn backwards_timestamp_does_not_underflow_or_merge() {
        let mut recorder = GuideRecorder::new(false);
        assert!(matches!(
            recorder.record_click(click(10.0, 10.0, 2_000)),
            StepOutcome::Added(_)
        ));
        assert!(matches!(
            recorder.record_click(click(10.0, 10.0, 1_900)),
            StepOutcome::Added(_)
        ));
        assert_eq!(recorder.len(), 2);
    }

    #[test]
    fn manual_shortcut_always_adds_a_step_even_near_previous_click() {
        let mut recorder = GuideRecorder::new(false);
        assert!(matches!(
            recorder.record_click(click(10.0, 20.0, 1_000)),
            StepOutcome::Added(_)
        ));
        let manual = ClickEvent {
            manual_shortcut: true,
            ..click(10.0, 20.0, 1_100)
        };
        assert!(matches!(recorder.record_click(manual), StepOutcome::Added(_)));
        assert_eq!(recorder.len(), 2);
    }

    #[test]
    fn password_field_click_is_skipped_without_storing_a_step_or_picture() {
        let mut recorder = GuideRecorder::new(true);
        let password_click = ClickEvent {
            element_name: Some("Password".to_string()),
            is_password_field: true,
            ..click(50.0, 60.0, 1_000)
        };
        assert_eq!(recorder.record_click(password_click), StepOutcome::SkippedPassword);
        assert!(recorder.is_empty());
        assert!(recorder.steps().is_empty());

        let manual_password = ClickEvent {
            is_password_field: true,
            manual_shortcut: true,
            ..click(50.0, 60.0, 2_000)
        };
        assert_eq!(recorder.record_click(manual_password), StepOutcome::SkippedPassword);
        assert!(recorder.is_empty());
    }

    #[test]
    fn pausing_suppresses_clicks_and_resuming_continues_recording() {
        let mut recorder = GuideRecorder::new(false);
        assert!(matches!(
            recorder.record_click(click(10.0, 10.0, 0)),
            StepOutcome::Added(_)
        ));
        recorder.pause(true);
        assert!(recorder.is_paused());
        assert_eq!(recorder.record_click(click(50.0, 50.0, 1_000)), StepOutcome::Paused);
        assert_eq!(recorder.len(), 1);

        recorder.pause(false);
        assert!(!recorder.is_paused());
        match recorder.record_click(click(90.0, 90.0, 2_000)) {
            StepOutcome::Added(step) => {
                assert_eq!(step.index, 2);
                assert_eq!(step.heading, "Step 2");
            }
            other => panic!("expected step to be added after resume, got {other:?}"),
        }
    }

    #[test]
    fn recorder_stops_at_max_steps() {
        let mut recorder = GuideRecorder::new(false);
        for i in 0..MAX_STEPS {
            let outcome = recorder.record_click(click(i as f64 * 50.0, 0.0, i as u64 * 1_000));
            assert!(matches!(outcome, StepOutcome::Added(_)));
        }
        assert_eq!(recorder.len(), MAX_STEPS);

        assert_eq!(
            recorder.record_click(click(50_000.0, 0.0, 500_000)),
            StepOutcome::LimitReached
        );
        let manual = ClickEvent {
            manual_shortcut: true,
            ..click(50_000.0, 0.0, 501_000)
        };
        assert_eq!(recorder.record_click(manual), StepOutcome::LimitReached);
        assert_eq!(recorder.len(), MAX_STEPS);
    }

    #[test]
    fn non_finite_coordinates_are_rejected_without_panic() {
        let mut recorder = GuideRecorder::new(false);
        for (x, y) in [
            (f64::NAN, 0.0),
            (0.0, f64::NAN),
            (f64::INFINITY, 10.0),
            (10.0, f64::NEG_INFINITY),
        ] {
            assert_eq!(recorder.record_click(click(x, y, 1_000)), StepOutcome::InvalidInput);
        }
        assert!(recorder.is_empty());
    }

    #[test]
    fn huge_finite_coordinates_do_not_overflow_double_click_distance() {
        let mut recorder = GuideRecorder::new(false);
        assert!(matches!(
            recorder.record_click(click(f64::MAX, 0.0, 1_000)),
            StepOutcome::Added(_)
        ));
        assert!(matches!(
            recorder.record_click(click(f64::MIN, 0.0, 1_100)),
            StepOutcome::Added(_)
        ));
        assert_eq!(recorder.len(), 2);
    }

    #[test]
    fn platform_hint_mentions_the_manual_shortcut() {
        let hint = platform_accessibility_hint();
        assert!(!hint.is_empty());
        assert!(hint.contains("manual shortcut"));
    }

    #[test]
    fn guide_step_serializes_with_camel_case_and_no_sensitive_fields() {
        let step = GuideStep {
            index: 1,
            heading: "Click Save".to_string(),
            x: 12.0,
            y: 34.0,
            at_ms: 567,
            has_picture: true,
        };
        let json = serde_json::to_value(&step).expect("serialize guide step");
        assert_eq!(json["hasPicture"], serde_json::json!(true));
        assert_eq!(json["atMs"], serde_json::json!(567));
        let obj = json.as_object().expect("guide step object");
        assert_eq!(obj.len(), 6);
    }
}
