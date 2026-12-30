//! Frozen multi-screen capture overlay: keeps original full-resolution pixels in memory,
//! reuses hidden overlay windows across sessions, crops directly from raw RGBA pixels, and
//! drops idle windows after five minutes.
use super::{engine, CaptureSession, OverlayDoneAsk, OverlayOpenAsk};
use crate::preview::Stills;
use ff_broker::Broker;
use ff_core::capture::{StillAsk, TakePart, TakePartKind};
use ff_core::{Area, FfError, Result};
use serde::Serialize;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};

/// Hidden overlay windows stay warm for five minutes, then close to free memory.
pub const IDLE_DROP: Duration = Duration::from_secs(300);

/// Prefix for overlay window labels (`capture-overlay`, `capture-overlay-1`, ...).
pub const OVERLAY_LABEL_PREFIX: &str = "capture-overlay";

/// Event emitted to a reused hidden overlay window when a fresh capture session opens.
pub const OVERLAY_REFRESH_EVENT: &str = "capture-overlay-refresh";

const MAX_SCREENS: usize = 16;
const MAX_DIMENSION: u32 = 100_000;
const MAX_OUTPUT_BYTES: usize = 256 << 20;
const MAX_COORD: f64 = 10_000_000.0;
const MAX_MODE_LEN: usize = 40;
const MAX_LABEL_LEN: usize = 200;
const TAKE_FILENAME: &str = "Screen picture.png";

/// Original full-resolution pixels for one captured screen in an active overlay session.
#[derive(Debug, Clone, PartialEq)]
pub struct StillPixels {
    pub token: String,
    pub source_id: String,
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub rgba: Vec<u8>,
}

impl StillPixels {
    pub fn from_still(token: String, still: engine::Still) -> Result<Self> {
        let pixels = Self {
            token,
            source_id: still.source.id,
            origin_x: still.source.x,
            origin_y: still.source.y,
            width: still.width,
            height: still.height,
            scale: still.source.scale,
            rgba: still.rgba,
        };
        pixels.validate()?;
        Ok(pixels)
    }

    pub fn validate(&self) -> Result<()> {
        if self.width == 0 || self.height == 0 || self.width > MAX_DIMENSION || self.height > MAX_DIMENSION {
            return Err(FfError::invalid("the screen picture is out of range"));
        }
        if !self.scale.is_finite() || !(0.1..=20.0).contains(&self.scale) {
            return Err(FfError::invalid("the screen scale is out of range"));
        }
        let expected = (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
        if self.rgba.len() != expected {
            return Err(FfError::invalid("the screen picture size is wrong"));
        }
        Ok(())
    }

    fn right(&self) -> i64 {
        self.origin_x as i64 + self.width as i64
    }

    fn bottom(&self) -> i64 {
        self.origin_y as i64 + self.height as i64
    }
}

/// Metadata pushed to a reused overlay window via [`OVERLAY_REFRESH_EVENT`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayRefreshPayload {
    pub token: String,
    pub mode: String,
    pub scale: f32,
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug)]
struct ActiveOverlay {
    mode: String,
    label: Option<String>,
    stills: Vec<StillPixels>,
}

impl ActiveOverlay {
    fn tokens(&self) -> Vec<String> {
        self.stills.iter().map(|s| s.token.clone()).collect()
    }
}

#[derive(Debug, Default)]
struct OverlayInner {
    opening: bool,
    active: Option<ActiveOverlay>,
    window_labels: Vec<String>,
    hidden_at: Option<Instant>,
    idle_generation: u64,
}

impl OverlayInner {
    fn active_tokens(&self) -> Option<Vec<String>> {
        self.active.as_ref().map(ActiveOverlay::tokens)
    }

    fn finish_with_token(&mut self, token: &str, now: Instant) -> Result<(ActiveOverlay, Vec<String>, u64)> {
        if token.is_empty() || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(FfError::invalid("the capture overlay token is not valid"));
        }
        let matches = self
            .active
            .as_ref()
            .is_some_and(|session| session.stills.iter().any(|s| s.token == token));
        if !matches {
            return Err(FfError::invalid("the capture overlay is no longer active"));
        }
        let session = self
            .active
            .take()
            .ok_or_else(|| FfError::invalid("the capture overlay is no longer active"))?;
        self.hidden_at = Some(now);
        self.idle_generation = self.idle_generation.wrapping_add(1);
        Ok((session, self.window_labels.clone(), self.idle_generation))
    }

    fn take_idle_windows(&mut self, now: Instant, expected_gen: Option<u64>) -> Vec<String> {
        if self.active.is_some() || self.opening {
            return Vec::new();
        }
        if let Some(generation) = expected_gen {
            if self.idle_generation != generation {
                return Vec::new();
            }
        }
        if !should_drop_idle(self.hidden_at, now) {
            return Vec::new();
        }
        self.hidden_at = None;
        std::mem::take(&mut self.window_labels)
    }

    fn mark_window_destroyed(&mut self, label: &str) {
        self.window_labels.retain(|existing| existing != label);
        if self.window_labels.is_empty() && self.active.is_none() {
            self.hidden_at = None;
        }
    }
}

/// Shared state for the frozen-screen overlay. Register once with `app.manage(OverlayState::default())`.
#[derive(Clone, Default)]
pub struct OverlayState(Arc<Mutex<OverlayInner>>);

struct OpeningGuard(OverlayState);

impl Drop for OpeningGuard {
    fn drop(&mut self) {
        let mut inner = self.0 .0.lock().unwrap_or_else(|e| e.into_inner());
        inner.opening = false;
    }
}

impl OverlayState {
    pub fn is_active(&self) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).active.is_some()
    }

    pub fn active_tokens(&self) -> Option<Vec<String>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).active_tokens()
    }

    pub fn window_labels(&self) -> Vec<String> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).window_labels.clone()
    }

    fn try_begin_open(&self) -> Result<BeginOpen> {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tokens) = inner.active_tokens() {
            return Ok(BeginOpen::AlreadyActive {
                tokens,
                labels: inner.window_labels.clone(),
            });
        }
        if inner.opening {
            return Err(FfError::invalid("a capture overlay is already opening"));
        }
        inner.opening = true;
        Ok(BeginOpen::Proceed(OpeningGuard(self.clone())))
    }

    fn install_active(&self, mode: String, label: Option<String>, stills: Vec<StillPixels>) -> Result<Vec<String>> {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = inner.active_tokens() {
            return Ok(existing);
        }
        let tokens = stills.iter().map(|s| s.token.clone()).collect();
        inner.active = Some(ActiveOverlay { mode, label, stills });
        inner.hidden_at = None;
        inner.idle_generation = inner.idle_generation.wrapping_add(1);
        Ok(tokens)
    }

    fn clear_active_now(&self) -> Vec<String> {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let tokens = inner.active.take().map(|a| a.tokens()).unwrap_or_default();
        if !inner.window_labels.is_empty() {
            inner.hidden_at = Some(Instant::now());
            inner.idle_generation = inner.idle_generation.wrapping_add(1);
        }
        tokens
    }

    fn set_window_labels(&self, labels: Vec<String>) -> Vec<String> {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let stale: Vec<String> = inner
            .window_labels
            .iter()
            .filter(|old| !labels.contains(old))
            .cloned()
            .collect();
        inner.window_labels = labels;
        stale
    }

    fn record_hidden_labels(&self, labels: Vec<String>) -> u64 {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        inner.window_labels = labels;
        inner.hidden_at = Some(Instant::now());
        inner.idle_generation = inner.idle_generation.wrapping_add(1);
        inner.idle_generation
    }

    fn finish_for_token(&self, token: &str) -> Result<(ActiveOverlay, Vec<String>, u64)> {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        inner.finish_with_token(token, Instant::now())
    }

    fn mark_window_destroyed(&self, label: &str) {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        inner.mark_window_destroyed(label);
    }

    fn take_idle_windows(&self, now: Instant, expected_gen: Option<u64>) -> Vec<String> {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        inner.take_idle_windows(now, expected_gen)
    }
}

enum BeginOpen {
    AlreadyActive { tokens: Vec<String>, labels: Vec<String> },
    Proceed(OpeningGuard),
}

/// Returns the window label for screen index `i`.
pub fn window_label(index: usize) -> String {
    if index == 0 {
        OVERLAY_LABEL_PREFIX.to_owned()
    } else {
        format!("{OVERLAY_LABEL_PREFIX}-{index}")
    }
}

/// Returns true once hidden overlay windows have been idle for at least [`IDLE_DROP`].
pub fn should_drop_idle(hidden_at: Option<Instant>, now: Instant) -> bool {
    matches!(hidden_at, Some(at) if now.saturating_duration_since(at) >= IDLE_DROP)
}

fn validate_area(area: &Area) -> Result<(i64, i64, i64, i64)> {
    let vals = [area.x as f64, area.y as f64, area.w as f64, area.h as f64];
    if !vals.iter().all(|v| v.is_finite()) {
        return Err(FfError::invalid("the selected area is not valid"));
    }
    let [x, y, w, h] = vals;
    if w <= 0.0 || h <= 0.0 || w > MAX_DIMENSION as f64 || h > MAX_DIMENSION as f64 {
        return Err(FfError::invalid("the selected area is empty"));
    }
    if x.abs() > MAX_COORD || y.abs() > MAX_COORD {
        return Err(FfError::invalid("the selected area is out of range"));
    }
    let x0 = x.round() as i64;
    let y0 = y.round() as i64;
    let x1 = (x + w).round() as i64;
    let y1 = (y + h).round() as i64;
    if x1 <= x0 || y1 <= y0 {
        return Err(FfError::invalid("the selected area is empty"));
    }
    check_output_size((x1 - x0) as u32, (y1 - y0) as u32)?;
    Ok((x0, y0, x1, y1))
}

fn check_output_size(width: u32, height: u32) -> Result<usize> {
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(FfError::invalid("the selected area is out of range"));
    }
    let bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| FfError::invalid("the selected area is too large"))?;
    if bytes > MAX_OUTPUT_BYTES {
        return Err(FfError::invalid("the selected area is too large"));
    }
    Ok(bytes)
}

/// Crops `area` (in virtual desktop real physical pixels) directly from one still's raw RGBA
/// buffer, clamping cleanly to the screen's bounds.
pub fn crop_rgba(still: &StillPixels, area: &Area) -> Result<(u32, u32, Vec<u8>)> {
    still.validate()?;
    let (req_x0, req_y0, req_x1, req_y1) = validate_area(area)?;

    let sx0 = still.origin_x as i64;
    let sy0 = still.origin_y as i64;
    let ix0 = req_x0.max(sx0);
    let iy0 = req_y0.max(sy0);
    let ix1 = req_x1.min(still.right());
    let iy1 = req_y1.min(still.bottom());

    if ix1 <= ix0 || iy1 <= iy0 {
        return Err(FfError::invalid("the selected area is outside the screen"));
    }

    let out_w = u32::try_from(ix1 - ix0).map_err(|_| FfError::invalid("the selected area is too large"))?;
    let out_h = u32::try_from(iy1 - iy0).map_err(|_| FfError::invalid("the selected area is too large"))?;
    let total = check_output_size(out_w, out_h)?;

    let src_stride = (still.width as usize)
        .checked_mul(4)
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    let row_bytes = (out_w as usize)
        .checked_mul(4)
        .ok_or_else(|| FfError::invalid("the selected area is too large"))?;
    let src_x = (ix0 - sx0) as usize;
    let src_y = (iy0 - sy0) as usize;

    let mut out = Vec::with_capacity(total);
    for row in 0..out_h as usize {
        let start = (src_y + row)
            .checked_mul(src_stride)
            .and_then(|o| o.checked_add(src_x * 4))
            .ok_or_else(|| FfError::invalid("the selected area is out of range"))?;
        let end = start
            .checked_add(row_bytes)
            .ok_or_else(|| FfError::invalid("the selected area is out of range"))?;
        let slice = still
            .rgba
            .get(start..end)
            .ok_or_else(|| FfError::invalid("the screen picture size is wrong"))?;
        out.extend_from_slice(slice);
    }

    Ok((out_w, out_h, out))
}

/// Crops `area` (in virtual desktop real physical pixels) across one or more screens directly
/// from their original RGBA buffers. A single screen clamps at its edges. Multiple screens
/// composite into one canvas covering the union of their intersections, with transparent pixels
/// where no screen covers the area.
pub fn crop_across_screens(stills: &[StillPixels], area: &Area) -> Result<(u32, u32, Vec<u8>)> {
    if stills.is_empty() {
        return Err(FfError::invalid("no screen picture is available"));
    }
    if stills.len() == 1 {
        return crop_rgba(&stills[0], area);
    }
    let (req_x0, req_y0, req_x1, req_y1) = validate_area(area)?;

    let mut overlaps: Vec<(&StillPixels, i64, i64, i64, i64)> = Vec::new();
    let mut union_x0 = i64::MAX;
    let mut union_y0 = i64::MAX;
    let mut union_x1 = i64::MIN;
    let mut union_y1 = i64::MIN;

    for still in stills {
        still.validate()?;
        let ix0 = req_x0.max(still.origin_x as i64);
        let iy0 = req_y0.max(still.origin_y as i64);
        let ix1 = req_x1.min(still.right());
        let iy1 = req_y1.min(still.bottom());
        if ix1 > ix0 && iy1 > iy0 {
            union_x0 = union_x0.min(ix0);
            union_y0 = union_y0.min(iy0);
            union_x1 = union_x1.max(ix1);
            union_y1 = union_y1.max(iy1);
            overlaps.push((still, ix0, iy0, ix1, iy1));
        }
    }

    if overlaps.is_empty() {
        return Err(FfError::invalid("the selected area is outside all screens"));
    }

    let out_w = u32::try_from(union_x1 - union_x0).map_err(|_| FfError::invalid("the selected area is too large"))?;
    let out_h = u32::try_from(union_y1 - union_y0).map_err(|_| FfError::invalid("the selected area is too large"))?;
    let total = check_output_size(out_w, out_h)?;
    let dst_stride = (out_w as usize)
        .checked_mul(4)
        .ok_or_else(|| FfError::invalid("the selected area is too large"))?;

    let mut out = vec![0u8; total];
    for (still, ix0, iy0, ix1, iy1) in overlaps {
        let src_stride = (still.width as usize)
            .checked_mul(4)
            .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
        let copy_w = (ix1 - ix0) as usize;
        let copy_h = (iy1 - iy0) as usize;
        let row_bytes = copy_w
            .checked_mul(4)
            .ok_or_else(|| FfError::invalid("the selected area is too large"))?;
        let src_x = (ix0 - still.origin_x as i64) as usize;
        let src_y = (iy0 - still.origin_y as i64) as usize;
        let dst_x = (ix0 - union_x0) as usize;
        let dst_y = (iy0 - union_y0) as usize;

        for row in 0..copy_h {
            let src_start = (src_y + row)
                .checked_mul(src_stride)
                .and_then(|o| o.checked_add(src_x * 4))
                .ok_or_else(|| FfError::invalid("the selected area is out of range"))?;
            let src_end = src_start
                .checked_add(row_bytes)
                .ok_or_else(|| FfError::invalid("the selected area is out of range"))?;
            let dst_start = (dst_y + row)
                .checked_mul(dst_stride)
                .and_then(|o| o.checked_add(dst_x * 4))
                .ok_or_else(|| FfError::invalid("the selected area is out of range"))?;
            let dst_end = dst_start
                .checked_add(row_bytes)
                .ok_or_else(|| FfError::invalid("the selected area is out of range"))?;
            let src_slice = still
                .rgba
                .get(src_start..src_end)
                .ok_or_else(|| FfError::invalid("the screen picture size is wrong"))?;
            let dst_slice = out
                .get_mut(dst_start..dst_end)
                .ok_or_else(|| FfError::invalid("the selected area is out of range"))?;
            dst_slice.copy_from_slice(src_slice);
        }
    }

    Ok((out_w, out_h, out))
}

fn validate_open_ask(ask: &OverlayOpenAsk) -> Result<()> {
    if ask.mode.is_empty() || ask.mode.len() > MAX_MODE_LEN || ask.mode.chars().any(char::is_control) {
        return Err(FfError::invalid("choose a capture mode"));
    }
    if let Some(label) = &ask.label {
        if label.len() > MAX_LABEL_LEN || label.chars().any(char::is_control) {
            return Err(FfError::invalid("the capture label is out of range"));
        }
    }
    Ok(())
}

/// Percent-encodes one query parameter value without extra dependencies.
pub fn encode_query_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut out, "%{byte:02X}");
        }
    }
    out
}

fn overlay_url(payload: &OverlayRefreshPayload) -> String {
    format!(
        "index.html?window={OVERLAY_LABEL_PREFIX}&token={}&mode={}&scale={}&originX={}&originY={}&w={}&h={}",
        encode_query_component(&payload.token),
        encode_query_component(&payload.mode),
        payload.scale,
        payload.origin_x,
        payload.origin_y,
        payload.width,
        payload.height,
    )
}

fn forget_tokens(stills: &Stills, tokens: &[String]) {
    for token in tokens {
        stills.forget(token);
    }
}

fn hide_windows(app: &AppHandle, labels: &[String]) {
    for label in labels {
        if let Some(win) = app.get_webview_window(label) {
            let _ = win.hide();
        }
    }
}

fn focus_windows(app: &AppHandle, labels: &[String]) {
    for label in labels {
        if let Some(win) = app.get_webview_window(label) {
            let _ = win.show();
            let _ = win.set_focus();
        }
    }
}

fn schedule_idle_drop(app: AppHandle, generation: u64) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(IDLE_DROP).await;
        if let Some(state) = app.try_state::<OverlayState>() {
            let stale = state.take_idle_windows(Instant::now(), Some(generation));
            for label in stale {
                if let Some(win) = app.get_webview_window(&label) {
                    let _ = win.close();
                }
            }
        }
    });
}

/// Closes any hidden overlay windows that have been idle for at least [`IDLE_DROP`].
pub fn close_idle(app: &AppHandle) {
    let Some(state) = app.try_state::<OverlayState>() else {
        return;
    };
    let stale = state.take_idle_windows(Instant::now(), None);
    for label in stale {
        if let Some(win) = app.get_webview_window(&label) {
            let _ = win.close();
        }
    }
}

/// Captures every screen first, stores full-resolution pixels in memory, and shows or reuses
/// one frameless always-on-top overlay window per screen.
///
/// If an overlay is already active, focuses the existing windows and returns their tokens
/// without replacing the active stills.
pub fn open(
    app: &AppHandle,
    session: &CaptureSession,
    stills: &Stills,
    state: &OverlayState,
    ask: OverlayOpenAsk,
) -> Result<Vec<String>> {
    validate_open_ask(&ask)?;

    let _guard = match state.try_begin_open()? {
        BeginOpen::AlreadyActive { tokens, labels } => {
            focus_windows(app, &labels);
            return Ok(tokens);
        }
        BeginOpen::Proceed(guard) => guard,
    };

    let captured = session.engine().stills(&StillAsk::default())?;
    if captured.is_empty() {
        return Err(FfError::invalid("no screen picture is available"));
    }
    if captured.len() > MAX_SCREENS {
        return Err(FfError::invalid("too many screens to capture at once"));
    }

    let mut stored: Vec<StillPixels> = Vec::with_capacity(captured.len());
    let mut payloads: Vec<OverlayRefreshPayload> = Vec::with_capacity(captured.len());
    let mut created_tokens: Vec<String> = Vec::with_capacity(captured.len());

    for raw in captured {
        let png = match crate::preview::encode_png(raw.width, raw.height, &raw.rgba) {
            Ok(bytes) => bytes,
            Err(err) => {
                forget_tokens(stills, &created_tokens);
                return Err(err);
            }
        };
        let token = match stills.remember(png) {
            Ok(token) => token,
            Err(err) => {
                forget_tokens(stills, &created_tokens);
                return Err(err);
            }
        };
        created_tokens.push(token.clone());
        let pixels = match StillPixels::from_still(token.clone(), raw) {
            Ok(p) => p,
            Err(err) => {
                forget_tokens(stills, &created_tokens);
                return Err(err);
            }
        };
        payloads.push(OverlayRefreshPayload {
            token,
            mode: ask.mode.clone(),
            scale: pixels.scale,
            origin_x: pixels.origin_x,
            origin_y: pixels.origin_y,
            width: pixels.width,
            height: pixels.height,
        });
        stored.push(pixels);
    }

    let tokens = state.install_active(ask.mode, ask.label, stored)?;
    let mut used_labels: Vec<String> = Vec::with_capacity(payloads.len());

    for (index, payload) in payloads.iter().enumerate() {
        let label = window_label(index);
        let pos = PhysicalPosition::new(payload.origin_x, payload.origin_y);
        let size = PhysicalSize::new(payload.width, payload.height);

        let win = if let Some(existing) = app.get_webview_window(&label) {
            let _ = existing.set_position(pos);
            let _ = existing.set_size(size);
            let _ = existing.emit(OVERLAY_REFRESH_EVENT, payload);
            existing
        } else {
            let url = WebviewUrl::App(overlay_url(payload).into());
            let logical_w = (payload.width as f64 / payload.scale as f64).max(1.0);
            let logical_h = (payload.height as f64 / payload.scale as f64).max(1.0);
            let logical_x = payload.origin_x as f64 / payload.scale as f64;
            let logical_y = payload.origin_y as f64 / payload.scale as f64;

            let built = match WebviewWindowBuilder::new(app, &label, url)
                .title("QuireHut capture")
                .decorations(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .resizable(false)
                .visible(false)
                .position(logical_x, logical_y)
                .inner_size(logical_w, logical_h)
                .build()
            {
                Ok(win) => win,
                Err(_) => {
                    let old_tokens = state.clear_active_now();
                    forget_tokens(stills, &old_tokens);
                    forget_tokens(stills, &created_tokens);
                    let mut all_labels = state.window_labels();
                    for u in &used_labels {
                        if !all_labels.contains(u) {
                            all_labels.push(u.clone());
                        }
                    }
                    let generation = state.record_hidden_labels(all_labels);
                    hide_windows(app, &used_labels);
                    schedule_idle_drop(app.clone(), generation);
                    return Err(FfError::invalid("the capture overlay window is not available"));
                }
            };
            let _ = built.set_position(pos);
            let _ = built.set_size(size);

            let win_label = label.clone();
            let handle = app.clone();
            built.on_window_event(move |event| {
                if let WindowEvent::Destroyed = event {
                    if let Some(overlay) = handle.try_state::<OverlayState>() {
                        overlay.mark_window_destroyed(&win_label);
                    }
                }
            });
            built
        };

        let _ = win.show();
        let _ = win.set_focus();
        used_labels.push(label);
    }

    let stale_labels = state.set_window_labels(used_labels);
    for stale in stale_labels {
        if let Some(win) = app.get_webview_window(&stale) {
            let _ = win.close();
        }
    }

    Ok(tokens)
}

fn write_atomic_png(folder: &Path, png: &[u8]) -> Result<()> {
    let target = folder.join(TAKE_FILENAME);
    let tmp = folder.join(format!("{TAKE_FILENAME}.tmp"));
    let write_res = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp)?;
        file.write_all(png)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, &target)?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(err.into());
    }
    Ok(())
}

fn drop_take(broker: &Broker, take: &str) {
    let ask = serde_json::json!({ "step": "drop", "take": take, "release": true });
    let _ = broker.take(&ask.to_string(), &[]);
}

fn save_take(broker: &Broker, label: Option<String>, png: &[u8]) -> Result<serde_json::Value> {
    let (take, folder) = broker.begin_native_take("png", label)?;
    if let Err(err) = write_atomic_png(&folder, png) {
        drop_take(broker, &take);
        return Err(err);
    }
    let parts = vec![TakePart {
        kind: TakePartKind::Screen,
        file: TAKE_FILENAME.into(),
        start_ms: 0,
        duration_ms: 0,
    }];
    match broker.finish_native_take(&take, parts) {
        Ok(value) => Ok(value),
        Err(err) => {
            drop_take(broker, &take);
            Err(err)
        }
    }
}

/// Finishes or cancels the active overlay session.
///
/// Clears all preview stills from memory, hides overlay windows, and starts the five-minute
/// idle drop timer. When `ask.area` is present and `ask.cancel` is false, crops directly from
/// the original full-resolution RGBA pixels and saves a new PNG take via the broker.
pub fn done(
    app: &AppHandle,
    broker: &Broker,
    stills: &Stills,
    state: &OverlayState,
    ask: OverlayDoneAsk,
) -> Result<Option<serde_json::Value>> {
    let (active, labels, generation) = state.finish_for_token(&ask.token)?;
    let tokens = active.tokens();
    forget_tokens(stills, &tokens);
    hide_windows(app, &labels);
    schedule_idle_drop(app.clone(), generation);

    if ask.cancel {
        return Ok(None);
    }
    let Some(area) = ask.area else {
        return Ok(None);
    };

    let (width, height, rgba) = crop_across_screens(&active.stills, &area)?;
    let label = active.label;
    drop(active.stills);

    let png = crate::preview::encode_png(width, height, &rgba)?;
    let saved = save_take(broker, label, &png)?;
    Ok(Some(saved))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_still(token: &str, origin_x: i32, origin_y: i32, width: u32, height: u32, scale: f32) -> StillPixels {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let r = (x % 256) as u8;
                let g = (y % 256) as u8;
                let b = ((origin_x.unsigned_abs() + origin_y.unsigned_abs()) % 256) as u8;
                rgba.extend_from_slice(&[r, g, b, 255]);
            }
        }
        StillPixels {
            token: token.into(),
            source_id: format!("screen-{token}"),
            origin_x,
            origin_y,
            width,
            height,
            scale,
            rgba,
        }
    }

    fn pixel_at(width: u32, rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    }

    #[test]
    fn crop_rgba_matches_exact_source_pixels_at_scales_one_one_half_and_two() {
        for scale in [1.0_f32, 1.5_f32, 2.0_f32] {
            let still = make_still("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", 0, 0, 200, 120, scale);
            let area = Area {
                x: (10.0 * scale),
                y: (20.0 * scale),
                w: (40.0 * scale),
                h: (30.0 * scale),
            };
            let (w, h, out) = crop_rgba(&still, &area).unwrap();
            assert_eq!(w, (40.0 * scale).round() as u32);
            assert_eq!(h, (30.0 * scale).round() as u32);
            let x0 = area.x.round() as u32;
            let y0 = area.y.round() as u32;
            for py in 0..h {
                for px in 0..w {
                    assert_eq!(
                        pixel_at(w, &out, px, py),
                        pixel_at(still.width, &still.rgba, x0 + px, y0 + py),
                        "scale {scale} pixel ({px},{py})"
                    );
                }
            }
        }
    }

    #[test]
    fn crop_clamps_cleanly_when_area_crosses_single_screen_edge() {
        let still = make_still("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", 0, 0, 100, 80, 1.0);
        let area = Area {
            x: 80.0,
            y: -10.0,
            w: 50.0,
            h: 40.0,
        };
        let (w, h, out) = crop_rgba(&still, &area).unwrap();
        assert_eq!((w, h), (20, 30));
        assert_eq!(pixel_at(w, &out, 0, 0), pixel_at(still.width, &still.rgba, 80, 0));
        assert_eq!(pixel_at(w, &out, 19, 29), pixel_at(still.width, &still.rgba, 99, 29));

        let (w2, h2, out2) = crop_across_screens(std::slice::from_ref(&still), &area).unwrap();
        assert_eq!((w2, h2, out2), (w, h, out));
    }

    #[test]
    fn crop_across_screens_composites_adjacent_screens_and_keeps_gaps_transparent() {
        let left = make_still("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", 0, 0, 60, 50, 2.0);
        let right = make_still("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", 60, 0, 60, 30, 1.0);
        let area = Area {
            x: 40.0,
            y: 10.0,
            w: 40.0,
            h: 30.0,
        };
        let (w, h, out) = crop_across_screens(&[left.clone(), right.clone()], &area).unwrap();
        assert_eq!((w, h), (40, 30));

        // Left screen covers local x 0..20, full height 0..30.
        assert_eq!(pixel_at(w, &out, 0, 0), pixel_at(left.width, &left.rgba, 40, 10));
        assert_eq!(pixel_at(w, &out, 19, 29), pixel_at(left.width, &left.rgba, 59, 39));
        // Right screen covers local x 20..40, height 0..20 (global y 10..30).
        assert_eq!(pixel_at(w, &out, 20, 0), pixel_at(right.width, &right.rgba, 0, 10));
        assert_eq!(pixel_at(w, &out, 39, 19), pixel_at(right.width, &right.rgba, 19, 29));
        // Uncovered lower-right corner stays transparent.
        assert_eq!(pixel_at(w, &out, 20, 20), [0, 0, 0, 0]);
        assert_eq!(pixel_at(w, &out, 39, 29), [0, 0, 0, 0]);
    }

    #[test]
    fn a_second_open_while_active_keeps_existing_session_and_tokens() {
        let state = OverlayState::default();
        let first = make_still("11111111111111111111111111111111", 0, 0, 10, 10, 1.0);
        let tokens = state
            .install_active("area".into(), Some("First".into()), vec![first])
            .unwrap();
        assert_eq!(tokens, vec!["11111111111111111111111111111111"]);
        state.set_window_labels(vec![window_label(0)]);

        match state.try_begin_open().unwrap() {
            BeginOpen::AlreadyActive { tokens, labels } => {
                assert_eq!(tokens, vec!["11111111111111111111111111111111"]);
                assert_eq!(labels, vec!["capture-overlay"]);
            }
            BeginOpen::Proceed(_) => panic!("expected active overlay to block a second open"),
        }
        assert_eq!(
            state.active_tokens(),
            Some(vec!["11111111111111111111111111111111".to_owned()])
        );
    }

    #[test]
    fn cancel_clears_active_session_and_starts_idle_clock_without_drop_before_five_minutes() {
        let state = OverlayState::default();
        let still = make_still("22222222222222222222222222222222", 0, 0, 10, 10, 1.0);
        state.install_active("area".into(), None, vec![still]).unwrap();
        state.set_window_labels(vec![window_label(0)]);

        let (active, labels, _gen) = state.finish_for_token("22222222222222222222222222222222").unwrap();
        assert_eq!(active.tokens(), vec!["22222222222222222222222222222222"]);
        assert_eq!(labels, vec!["capture-overlay"]);
        assert!(!state.is_active());
        assert_eq!(state.active_tokens(), None);

        let hidden_at = state.0.lock().unwrap().hidden_at.unwrap();
        assert!(state
            .take_idle_windows(hidden_at + Duration::from_secs(299), None)
            .is_empty());
        assert_eq!(
            state.take_idle_windows(hidden_at + Duration::from_secs(300), None),
            vec!["capture-overlay"]
        );
        assert!(state.window_labels().is_empty());
    }

    #[test]
    fn idle_drop_only_triggers_at_or_after_five_minutes() {
        let start = Instant::now();
        assert!(!should_drop_idle(None, start + IDLE_DROP));
        assert!(!should_drop_idle(Some(start), start + Duration::from_secs(299)));
        assert!(should_drop_idle(Some(start), start + Duration::from_secs(300)));
        assert!(should_drop_idle(Some(start), start + Duration::from_secs(600)));
    }

    #[test]
    fn invalid_and_hostile_inputs_return_errors_without_panicking() {
        let still = make_still("33333333333333333333333333333333", 0, 0, 20, 20, 1.0);
        for bad in [
            Area {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 10.0,
            },
            Area {
                x: 0.0,
                y: 0.0,
                w: 10.0,
                h: -5.0,
            },
            Area {
                x: f32::NAN,
                y: 0.0,
                w: 10.0,
                h: 10.0,
            },
            Area {
                x: 0.0,
                y: f32::INFINITY,
                w: 10.0,
                h: 10.0,
            },
            Area {
                x: 0.0,
                y: 0.0,
                w: 99_999.0,
                h: 99_999.0,
            },
            Area {
                x: 500.0,
                y: 500.0,
                w: 10.0,
                h: 10.0,
            },
            Area {
                x: 1.0e9,
                y: 0.0,
                w: 10.0,
                h: 10.0,
            },
        ] {
            assert!(crop_rgba(&still, &bad).is_err(), "expected error for {bad:?}");
        }
        assert!(crop_across_screens(
            &[],
            &Area {
                x: 0.0,
                y: 0.0,
                w: 5.0,
                h: 5.0
            }
        )
        .is_err());

        let state = OverlayState::default();
        assert!(state.finish_for_token("").is_err());
        assert!(state.finish_for_token("not-hex!").is_err());
        assert!(state.finish_for_token("44444444444444444444444444444444").is_err());

        let mut bad_still = still.clone();
        bad_still.rgba.pop();
        assert!(crop_rgba(
            &bad_still,
            &Area {
                x: 0.0,
                y: 0.0,
                w: 5.0,
                h: 5.0
            }
        )
        .is_err());

        assert!(validate_open_ask(&OverlayOpenAsk {
            mode: String::new(),
            label: None
        })
        .is_err());
        assert!(validate_open_ask(&OverlayOpenAsk {
            mode: "a\nb".into(),
            label: None
        })
        .is_err());
    }
}
