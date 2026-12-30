//! Pinned picture state, limits, geometry and window management.
use ff_broker::Broker;
use ff_core::FfError;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

/// Maximum number of pictures that may be pinned at the same time.
pub const MAX_PINS: usize = 20;
/// Minimum allowed width or height of a pinned picture window, in logical pixels.
pub const MIN_SIDE: u32 = 48;
/// Maximum allowed width or height of a pinned picture window, in logical pixels.
pub const MAX_SIDE: u32 = 8192;
/// Lowest allowed opacity so a pinned picture never becomes invisible by accident.
pub const MIN_OPACITY: f64 = 0.2;
/// Full opacity.
pub const MAX_OPACITY: f64 = 1.0;
/// Fallback width when a take does not report image dimensions.
pub const DEFAULT_WIDTH: u32 = 360;
/// Fallback height when a take does not report image dimensions.
pub const DEFAULT_HEIGHT: u32 = 240;
/// Window label prefix for individual pinned picture windows.
pub const PIN_WINDOW_PREFIX: &str = "capture-pin-";
/// Event sent to a pinned picture window when its stored state changes.
pub const PIN_STATE_EVENT: &str = "pin-state";

const DEFAULT_LABEL: &str = "Pinned picture";
const MAX_LABEL_CHARS: usize = 80;
const MAX_TAKE_LEN: usize = 64;
const CASCADE_STEP: i32 = 24;
const DEFAULT_ORIGIN_X: i32 = 120;
const DEFAULT_ORIGIN_Y: i32 = 120;

/// Stored metadata for one pinned picture window. Never contains a file path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinRecord {
    pub token: String,
    pub take: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub aspect: f64,
    pub opacity: f64,
    pub click_through: bool,
    pub label: String,
}

/// Request to pin an existing capture take as a floating window.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PinOpenAsk {
    pub take: String,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub label: Option<String>,
}

/// Action requested for one pinned picture or for all pinned pictures.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PinActAsk {
    pub action: String,
    pub token: Option<String>,
    pub dx: Option<i32>,
    pub dy: Option<i32>,
    pub width: Option<u32>,
    pub opacity: Option<f64>,
    pub click_through: Option<bool>,
}

/// Returns the Tauri window label for a pin token.
pub fn window_label(token: &str) -> String {
    format!("{PIN_WINDOW_PREFIX}{token}")
}

/// Checks that a pin token is exactly 32 ASCII hex digits.
pub fn is_valid_token(token: &str) -> bool {
    token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Checks that a take identifier is opaque and cannot resemble a filesystem path.
pub fn is_valid_take(take: &str) -> bool {
    !take.is_empty()
        && take.len() <= MAX_TAKE_LEN
        && take
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Clamps opacity to `0.2..=1.0`, rejecting NaN and infinite values.
pub fn clamp_opacity(value: f64) -> Result<f64, FfError> {
    if !value.is_finite() {
        return Err(FfError::invalid("opacity must be a finite number"));
    }
    Ok(value.clamp(MIN_OPACITY, MAX_OPACITY))
}

/// Clamps initial dimensions into `MIN_SIDE..=MAX_SIDE` and computes the aspect ratio.
pub fn aspect_dimensions(width: u32, height: u32) -> (u32, u32, f64) {
    let w = width.clamp(MIN_SIDE, MAX_SIDE);
    let h = height.clamp(MIN_SIDE, MAX_SIDE);
    (w, h, w as f64 / h as f64)
}

/// Computes a new `(width, height)` for `next_width` while keeping `aspect` and side bounds.
pub fn resize_keeping_aspect(aspect: f64, next_width: u32) -> (u32, u32) {
    let safe_aspect = if aspect.is_finite() && aspect > 0.0 {
        aspect
    } else {
        1.0
    };
    let mut w = next_width.clamp(MIN_SIDE, MAX_SIDE) as f64;
    let mut h = (w / safe_aspect).round();
    if h < MIN_SIDE as f64 {
        h = MIN_SIDE as f64;
        w = (h * safe_aspect).round().clamp(MIN_SIDE as f64, MAX_SIDE as f64);
    } else if h > MAX_SIDE as f64 {
        h = MAX_SIDE as f64;
        w = (h * safe_aspect).round().clamp(MIN_SIDE as f64, MAX_SIDE as f64);
    }
    (
        w.round().clamp(MIN_SIDE as f64, MAX_SIDE as f64) as u32,
        h.round().clamp(MIN_SIDE as f64, MAX_SIDE as f64) as u32,
    )
}

fn sanitize_label(label: Option<&str>) -> String {
    let cleaned: String = label
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_LABEL_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        DEFAULT_LABEL.to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn encode_query_value(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 15) as usize] as char);
        }
    }
    out
}

fn make_token() -> Result<String, FfError> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut raw = [0u8; 16];
    getrandom::fill(&mut raw).map_err(|_| FfError::invalid("a pin token could not be made"))?;
    let mut token = String::with_capacity(32);
    for b in raw {
        token.push(HEX[(b >> 4) as usize] as char);
        token.push(HEX[(b & 15) as usize] as char);
    }
    Ok(token)
}

fn missing_pin() -> FfError {
    FfError::invalid("that pinned picture is no longer open")
}

/// Pure, in-memory registry of open pinned pictures.
#[derive(Debug, Default)]
pub struct PinStore {
    pins: HashMap<String, PinRecord>,
}

impl PinStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.pins.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pins.is_empty()
    }

    pub fn get(&self, token: &str) -> Option<PinRecord> {
        if !is_valid_token(token) {
            return None;
        }
        self.pins.get(token).cloned()
    }

    pub fn list(&self) -> Vec<PinRecord> {
        self.pins.values().cloned().collect()
    }

    /// Registers a new pinned picture, enforcing `MAX_PINS` and dimension bounds.
    pub fn open(&mut self, take: impl Into<String>, x: i32, y: i32, w: u32, h: u32) -> Result<PinRecord, FfError> {
        self.open_with_label(take, x, y, w, h, DEFAULT_LABEL)
    }

    /// Registers a new pinned picture with a sanitized display label.
    pub fn open_with_label(
        &mut self,
        take: impl Into<String>,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        label: impl Into<String>,
    ) -> Result<PinRecord, FfError> {
        if self.pins.len() >= MAX_PINS {
            return Err(FfError::invalid("at most 20 pictures can be pinned at once"));
        }
        let take = take.into();
        if !is_valid_take(&take) {
            return Err(FfError::invalid("that capture cannot be pinned"));
        }
        let (width, height, aspect) = aspect_dimensions(w, h);
        let token = loop {
            let candidate = make_token()?;
            if !self.pins.contains_key(&candidate) {
                break candidate;
            }
        };
        let label_text = label.into();
        let record = PinRecord {
            token: token.clone(),
            take,
            x,
            y,
            width,
            height,
            aspect,
            opacity: MAX_OPACITY,
            click_through: false,
            label: sanitize_label(Some(&label_text)),
        };
        self.pins.insert(token, record.clone());
        Ok(record)
    }

    /// Moves a pinned picture by `(dx, dy)` logical pixels.
    pub fn move_by(&mut self, token: &str, dx: i32, dy: i32) -> Result<PinRecord, FfError> {
        let pin = self.pins.get_mut(token).ok_or_else(missing_pin)?;
        pin.x = pin.x.saturating_add(dx);
        pin.y = pin.y.saturating_add(dy);
        Ok(pin.clone())
    }

    /// Resizes a pinned picture to `width` while strictly preserving its initial aspect ratio.
    pub fn resize_width(&mut self, token: &str, width: u32) -> Result<PinRecord, FfError> {
        let pin = self.pins.get_mut(token).ok_or_else(missing_pin)?;
        let (w, h) = resize_keeping_aspect(pin.aspect, width);
        pin.width = w;
        pin.height = h;
        Ok(pin.clone())
    }

    /// Sets opacity for a pinned picture, clamping into `0.2..=1.0` and rejecting NaN/Inf.
    pub fn set_opacity(&mut self, token: &str, opacity: f64) -> Result<PinRecord, FfError> {
        let clamped = clamp_opacity(opacity)?;
        let pin = self.pins.get_mut(token).ok_or_else(missing_pin)?;
        pin.opacity = clamped;
        Ok(pin.clone())
    }

    /// Enables or disables click-through mode for one pinned picture.
    pub fn set_click_through(&mut self, token: &str, on: bool) -> Result<PinRecord, FfError> {
        let pin = self.pins.get_mut(token).ok_or_else(missing_pin)?;
        pin.click_through = on;
        Ok(pin.clone())
    }

    /// Turns click-through off on every pin that currently ignores clicks and returns their tokens.
    pub fn allow_clicks_all(&mut self) -> Vec<String> {
        let mut changed = Vec::new();
        for (token, pin) in &mut self.pins {
            if pin.click_through {
                pin.click_through = false;
                changed.push(token.clone());
            }
        }
        changed
    }

    /// Removes one pinned picture from the store.
    pub fn close(&mut self, token: &str) -> Option<PinRecord> {
        self.pins.remove(token)
    }

    /// Removes every pinned picture from the store and returns them so windows can be closed.
    pub fn close_all(&mut self) -> Vec<PinRecord> {
        self.pins.drain().map(|(_, record)| record).collect()
    }

    /// Returns true if any open pin currently ignores pointer clicks.
    pub fn any_click_through(&self) -> bool {
        self.pins.values().any(|pin| pin.click_through)
    }
}

fn lookup_take_meta(broker: &Broker, take: &str) -> (u32, u32, String) {
    let Ok(serde_json::Value::Array(items)) = broker.take(r#"{"step":"list"}"#, &[]) else {
        return (DEFAULT_WIDTH, DEFAULT_HEIGHT, DEFAULT_LABEL.to_owned());
    };
    for item in items {
        if item.get("take").and_then(|v| v.as_str()) == Some(take) {
            let w = item
                .get("width")
                .and_then(|v| v.as_u64())
                .and_then(|n| u32::try_from(n).ok())
                .filter(|&n| n > 0)
                .unwrap_or(DEFAULT_WIDTH);
            let h = item
                .get("height")
                .and_then(|v| v.as_u64())
                .and_then(|n| u32::try_from(n).ok())
                .filter(|&n| n > 0)
                .unwrap_or(DEFAULT_HEIGHT);
            let label = item
                .get("title")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .or_else(|| item.get("label").and_then(|v| v.as_str()));
            return (w, h, sanitize_label(label));
        }
    }
    (DEFAULT_WIDTH, DEFAULT_HEIGHT, DEFAULT_LABEL.to_owned())
}

fn pin_url(record: &PinRecord) -> String {
    format!(
        "index.html?window=capture-pin&token={}&take={}&width={}&height={}&opacity={}&clickThrough={}&label={}",
        record.token,
        record.take,
        record.width,
        record.height,
        record.opacity,
        if record.click_through { "1" } else { "0" },
        encode_query_value(&record.label),
    )
}

/// Managed Tauri state owning all open pinned picture windows.
#[derive(Clone, Default)]
pub struct PinState {
    store: Arc<Mutex<PinStore>>,
}

impl PinState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn any_click_through(&self) -> bool {
        self.store.lock().unwrap_or_else(|e| e.into_inner()).any_click_through()
    }

    pub fn list(&self) -> Vec<PinRecord> {
        self.store.lock().unwrap_or_else(|e| e.into_inner()).list()
    }

    /// Opens a new always-on-top frameless pinned picture window for a capture take.
    pub fn open(&self, app: &AppHandle, broker: &Broker, ask: PinOpenAsk) -> Result<bool, FfError> {
        if !is_valid_take(&ask.take) {
            return Err(FfError::invalid("that capture cannot be pinned"));
        }
        let (meta_w, meta_h, meta_label) = lookup_take_meta(broker, &ask.take);
        let width = ask.width.filter(|&w| w > 0).unwrap_or(meta_w);
        let height = ask.height.filter(|&h| h > 0).unwrap_or(meta_h);
        let label = ask
            .label
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&meta_label);

        let record = {
            let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
            let offset = (store.len() as i32).saturating_mul(CASCADE_STEP);
            let x = ask.x.unwrap_or_else(|| DEFAULT_ORIGIN_X.saturating_add(offset));
            let y = ask.y.unwrap_or_else(|| DEFAULT_ORIGIN_Y.saturating_add(offset));
            store.open_with_label(ask.take, x, y, width, height, label)?
        };

        let win_label = window_label(&record.token);
        let url = WebviewUrl::App(pin_url(&record).into());
        let win = match WebviewWindowBuilder::new(app, &win_label, url)
            .title("Pinned picture")
            .inner_size(record.width as f64, record.height as f64)
            .min_inner_size(MIN_SIDE as f64, MIN_SIDE as f64)
            .position(record.x as f64, record.y as f64)
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .visible(true)
            .build()
        {
            Ok(win) => win,
            Err(_) => {
                self.store
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .close(&record.token);
                return Err(FfError::invalid("the pinned picture window could not be opened"));
            }
        };

        let store = self.store.clone();
        let token = record.token.clone();
        win.on_window_event(move |event| {
            if let WindowEvent::Destroyed = event {
                store.lock().unwrap_or_else(|e| e.into_inner()).close(&token);
            }
        });
        Ok(true)
    }

    /// Runs one action on a pinned picture or across all pinned pictures.
    pub fn act(&self, app: &AppHandle, ask: PinActAsk) -> Result<(), FfError> {
        match ask.action.as_str() {
            "move" => {
                let token = ask.token.as_deref().ok_or_else(missing_pin)?;
                let record = self.store.lock().unwrap_or_else(|e| e.into_inner()).move_by(
                    token,
                    ask.dx.unwrap_or(0),
                    ask.dy.unwrap_or(0),
                )?;
                if let Some(win) = app.get_webview_window(&window_label(&record.token)) {
                    let _ = win.set_position(LogicalPosition::new(record.x as f64, record.y as f64));
                    let _ = win.emit(PIN_STATE_EVENT, &record);
                }
                Ok(())
            }
            "resize" => {
                let token = ask.token.as_deref().ok_or_else(missing_pin)?;
                let width = ask
                    .width
                    .ok_or_else(|| FfError::invalid("choose a width for the pinned picture"))?;
                let record = self
                    .store
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .resize_width(token, width)?;
                if let Some(win) = app.get_webview_window(&window_label(&record.token)) {
                    let _ = win.set_size(LogicalSize::new(record.width as f64, record.height as f64));
                    let _ = win.emit(PIN_STATE_EVENT, &record);
                }
                Ok(())
            }
            "opacity" => {
                let token = ask.token.as_deref().ok_or_else(missing_pin)?;
                let opacity = ask
                    .opacity
                    .ok_or_else(|| FfError::invalid("choose an opacity for the pinned picture"))?;
                let record = self
                    .store
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .set_opacity(token, opacity)?;
                if let Some(win) = app.get_webview_window(&window_label(&record.token)) {
                    let _ = win.emit(PIN_STATE_EVENT, &record);
                }
                Ok(())
            }
            "click-through" => {
                let token = ask.token.as_deref().ok_or_else(missing_pin)?;
                let on = ask.click_through.unwrap_or(true);
                let win = app.get_webview_window(&window_label(token)).ok_or_else(missing_pin)?;
                let mut record = self
                    .store
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .set_click_through(token, on)?;
                if win.set_ignore_cursor_events(on).is_err() {
                    if on {
                        // Roll back so the store stays truthful if the platform refused click-through.
                        record = self
                            .store
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .set_click_through(token, false)?;
                        let _ = win.emit(PIN_STATE_EVENT, &record);
                        return Err(FfError::invalid("click-through mode is not available here"));
                    }
                    // When turning click-through off, never report it stuck on without notifying.
                    let _ = win.emit(PIN_STATE_EVENT, &record);
                    return Err(FfError::invalid("clicks could not be restored on that pinned picture"));
                }
                let _ = win.emit(PIN_STATE_EVENT, &record);
                Ok(())
            }
            "allow-clicks-all" => {
                self.allow_clicks_all(app);
                Ok(())
            }
            "copy" => {
                let token = ask.token.as_deref().ok_or_else(missing_pin)?;
                let record = self
                    .store
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(token)
                    .ok_or_else(missing_pin)?;
                let broker = app
                    .try_state::<Arc<Broker>>()
                    .ok_or_else(|| FfError::invalid("the picture could not be copied"))?;
                let ask_json = serde_json::json!({
                    "step": "copy",
                    "take": record.take,
                    "file": false,
                })
                .to_string();
                broker.take(&ask_json, &[])?;
                Ok(())
            }
            "close" => {
                let token = ask.token.as_deref().ok_or_else(missing_pin)?;
                let removed = self.store.lock().unwrap_or_else(|e| e.into_inner()).close(token);
                let label = window_label(token);
                if let Some(win) = app.get_webview_window(&label) {
                    let _ = win.close();
                } else if removed.is_none() {
                    return Err(missing_pin());
                }
                Ok(())
            }
            "close-all" => {
                self.close_all(app);
                Ok(())
            }
            _ => Err(FfError::invalid("unknown pinned picture action")),
        }
    }

    /// Restores pointer clicks on every pinned picture window (for menu and tray recovery).
    pub fn allow_clicks_all(&self, app: &AppHandle) -> Vec<String> {
        let (tokens, snapshots) = {
            let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
            let tokens = store.allow_clicks_all();
            let snapshots: Vec<PinRecord> = tokens.iter().filter_map(|t| store.get(t)).collect();
            (tokens, snapshots)
        };
        for record in snapshots {
            if let Some(win) = app.get_webview_window(&window_label(&record.token)) {
                let _ = win.set_ignore_cursor_events(false);
                let _ = win.emit(PIN_STATE_EVENT, &record);
            }
        }
        tokens
    }

    /// Closes every pinned picture window and empties the store. Call during shutdown.
    pub fn close_all(&self, app: &AppHandle) -> Vec<PinRecord> {
        let removed = self.store.lock().unwrap_or_else(|e| e.into_inner()).close_all();
        for record in &removed {
            if let Some(win) = app.get_webview_window(&window_label(&record.token)) {
                let _ = win.close();
            }
        }
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_the_twenty_first_pin_and_allows_another_after_closing_one() {
        let mut store = PinStore::new();
        let mut tokens = Vec::new();
        for i in 0..MAX_PINS {
            let pin = store.open(format!("take-{i}"), i as i32 * 10, 20, 320, 240).unwrap();
            assert!(is_valid_token(&pin.token));
            tokens.push(pin.token);
        }
        assert_eq!(store.len(), MAX_PINS);
        let err = store.open("take-overflow", 0, 0, 320, 240).unwrap_err();
        assert!(err.to_string().contains("at most 20 pictures can be pinned at once"));

        let closed = store.close(&tokens[0]).unwrap();
        assert_eq!(closed.token, tokens[0]);
        assert_eq!(store.len(), MAX_PINS - 1);

        let replacement = store.open("take-replacement", 40, 40, 320, 240).unwrap();
        assert_eq!(store.len(), MAX_PINS);
        assert_ne!(replacement.token, tokens[0]);
    }

    #[test]
    fn preserves_aspect_ratio_and_bounds_during_resize() {
        let mut store = PinStore::new();
        let pin = store.open("take-wide", 0, 0, 800, 400).unwrap();
        assert!((pin.aspect - 2.0).abs() < 1e-9);

        let larger = store.resize_width(&pin.token, 1200).unwrap();
        assert_eq!((larger.width, larger.height), (1200, 600));

        let smaller = store.resize_width(&pin.token, 200).unwrap();
        assert_eq!((smaller.width, smaller.height), (200, 100));

        let clamped_low = store.resize_width(&pin.token, 10).unwrap();
        assert_eq!(clamped_low.height, MIN_SIDE);
        assert_eq!(clamped_low.width, MIN_SIDE * 2);

        let clamped_high = store.resize_width(&pin.token, 20_000).unwrap();
        assert_eq!(clamped_high.width, MAX_SIDE);
        assert_eq!(clamped_high.height, MAX_SIDE / 2);

        let tall = store.open("take-tall", 0, 0, 400, 800).unwrap();
        let tall_high = store.resize_width(&tall.token, 6000).unwrap();
        assert_eq!(tall_high.height, MAX_SIDE);
        assert_eq!(tall_high.width, MAX_SIDE / 2);
    }

    #[test]
    fn clamps_opacity_to_valid_range_and_rejects_non_finite_values() {
        let mut store = PinStore::new();
        let pin = store.open("take-alpha", 0, 0, 300, 200).unwrap();
        assert_eq!(pin.opacity, 1.0);

        assert_eq!(store.set_opacity(&pin.token, 0.05).unwrap().opacity, MIN_OPACITY);
        assert_eq!(store.set_opacity(&pin.token, 1.5).unwrap().opacity, MAX_OPACITY);
        assert_eq!(store.set_opacity(&pin.token, 0.65).unwrap().opacity, 0.65);

        assert!(store.set_opacity(&pin.token, f64::NAN).is_err());
        assert!(store.set_opacity(&pin.token, f64::INFINITY).is_err());
        assert!(store.set_opacity(&pin.token, f64::NEG_INFINITY).is_err());
        assert_eq!(store.get(&pin.token).unwrap().opacity, 0.65);
    }

    #[test]
    fn click_through_can_always_be_reversed_individually_and_for_all_pins() {
        let mut store = PinStore::new();
        let first = store.open("take-1", 0, 0, 200, 200).unwrap();
        let second = store.open("take-2", 20, 20, 200, 200).unwrap();
        let third = store.open("take-3", 40, 40, 200, 200).unwrap();
        assert!(!store.any_click_through());

        assert!(store.set_click_through(&first.token, true).unwrap().click_through);
        assert!(store.any_click_through());
        assert!(!store.set_click_through(&first.token, false).unwrap().click_through);
        assert!(!store.any_click_through());

        store.set_click_through(&second.token, true).unwrap();
        store.set_click_through(&third.token, true).unwrap();
        assert!(store.any_click_through());

        let mut restored = store.allow_clicks_all();
        restored.sort();
        let mut expected = vec![second.token.clone(), third.token.clone()];
        expected.sort();
        assert_eq!(restored, expected);
        assert!(!store.any_click_through());
        assert!(store.allow_clicks_all().is_empty());
    }

    #[test]
    fn close_all_empties_the_store_and_returns_every_removed_pin() {
        let mut store = PinStore::new();
        let a = store.open("take-a", 10, 20, 200, 150).unwrap();
        let b = store.open("take-b", 30, 40, 240, 180).unwrap();
        let removed = store.close_all();
        assert_eq!(removed.len(), 2);
        assert!(removed.iter().any(|p| p.token == a.token));
        assert!(removed.iter().any(|p| p.token == b.token));
        assert!(store.is_empty());
        assert!(!store.any_click_through());
    }

    #[test]
    fn unknown_tokens_and_path_like_takes_error_cleanly_without_panicking() {
        let mut store = PinStore::new();
        let unknown = "0123456789abcdef0123456789abcdef";
        assert!(store.get(unknown).is_none());
        assert!(store.get("not-a-token").is_none());
        assert!(store.move_by(unknown, 10, 10).is_err());
        assert!(store.resize_width(unknown, 300).is_err());
        assert!(store.set_opacity(unknown, 0.5).is_err());
        assert!(store.set_click_through(unknown, true).is_err());
        assert!(store.close(unknown).is_none());

        assert!(store.open("../secret", 0, 0, 100, 100).is_err());
        assert!(store.open("dir/file", 0, 0, 100, 100).is_err());
        assert!(store.open("dir\\file", 0, 0, 100, 100).is_err());
        assert!(store.open("", 0, 0, 100, 100).is_err());
    }

    #[test]
    fn move_by_updates_position_with_saturating_arithmetic() {
        let mut store = PinStore::new();
        let pin = store.open("take-move", i32::MAX - 2, -10, 200, 100).unwrap();
        let moved = store.move_by(&pin.token, 10, -5).unwrap();
        assert_eq!((moved.x, moved.y), (i32::MAX, -15));
    }
}
