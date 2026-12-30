//! Compact capture notification cards: bounded stack, corner placement, pauseable countdown, and safe actions.
use super::{CardActAsk, CardOpenAsk};
use ff_broker::{Broker, Command, Reply};
use ff_core::FfError;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::Instant;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

/// Maximum number of cards kept open at once. A newer card drops the oldest card without deleting its take.
pub const MAX_CARDS: usize = 3;
/// Auto-close delay while neither the pointer nor keyboard focus is on a card.
pub const AUTO_CLOSE_MS: u64 = 6_000;
/// Only recordings strictly longer than one minute ask before discarding.
pub const DISCARD_CONFIRM_MS: u64 = 60_000;
/// Distance from the monitor edge in logical pixels.
pub const MARGIN: i32 = 16;
/// Vertical gap between stacked cards in logical pixels.
pub const CARD_GAP: i32 = 10;
/// Card width in logical pixels.
pub const CARD_WIDTH: i32 = 320;
/// Card height in logical pixels.
pub const CARD_HEIGHT: i32 = 128;
/// Window labels for stacked cards.
/// `apps/desktop/src-tauri/capabilities/capture-card.json` must list all three labels when stacking is enabled.
pub const CARD_LABELS: [&str; MAX_CARDS] = ["capture-card", "capture-card-1", "capture-card-2"];
/// Event sent to card windows when their content or timer state changes.
pub const CARD_UPDATE_EVENT: &str = "card-update";
/// Event sent to the main window for actions that open an editor or viewer there.
pub const CARD_ACTION_EVENT: &str = "capture-card-action";

const MAX_TITLE_CHARS: usize = 160;
const PICTURE_ACTIONS: [&str; 11] = [
    "copy", "save", "mark", "pin", "text", "discard", "close", "hover", "leave", "focus", "blur",
];
const VIDEO_ACTIONS: [&str; 10] = [
    "play", "save", "studio", "gif", "discard", "close", "hover", "leave", "focus", "blur",
];
const PICTURE_BUTTONS: [&str; 6] = ["copy", "save", "mark", "pin", "text", "discard"];
const VIDEO_BUTTONS: [&str; 5] = ["play", "save", "studio", "gif", "discard"];

/// Which screen corner cards appear in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CardCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

impl CardCorner {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "top-left" => Some(Self::TopLeft),
            "top-right" => Some(Self::TopRight),
            "bottom-left" => Some(Self::BottomLeft),
            "bottom-right" => Some(Self::BottomRight),
            _ => None,
        }
    }
}

/// Whether a card shows a picture or a recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CardKind {
    Picture,
    Video,
}

impl CardKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "picture" | "screenshot" | "image" | "png" => Some(Self::Picture),
            "video" | "recording" | "mp4" | "webm" => Some(Self::Video),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Picture => "picture",
            Self::Video => "video",
        }
    }
}

/// Monitor work area in consistent logical coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorWorkArea {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Top-left corner of a card window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardPosition {
    pub x: i32,
    pub y: i32,
}

/// Input needed to add or refresh a card in [`CardStack`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenCardInput {
    pub take: String,
    pub kind: CardKind,
    pub title: String,
    pub duration_ms: Option<u64>,
    pub width: u32,
    pub height: u32,
    pub available_actions: Vec<String>,
    pub token: Option<String>,
    pub corner: CardCorner,
    pub close_after_ms: u64,
}

/// One open capture card. Holds only opaque handles and metadata, never file paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardEntry {
    pub slot: usize,
    pub label: String,
    pub take: String,
    pub kind: CardKind,
    pub title: String,
    pub duration_ms: Option<u64>,
    pub width: u32,
    pub height: u32,
    pub available_actions: Vec<String>,
    pub token: String,
    pub corner: CardCorner,
    pub x: i32,
    pub y: i32,
    pub remaining_ms: u64,
    pub hovered: bool,
    pub focused: bool,
    pub needs_discard_confirm: bool,
    pub confirming_discard: bool,
    #[serde(skip)]
    last_tick_ms: u64,
    #[serde(skip)]
    monitor: MonitorWorkArea,
}

/// Result of adding a card to [`CardStack`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenOutcome {
    pub opened: CardEntry,
    pub evicted: Option<CardEntry>,
    pub replaced: Option<CardEntry>,
}

/// True only for a 32-character hexadecimal take identifier.
pub fn valid_take_id(take: &str) -> bool {
    take.len() == 32 && take.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Returns true only for recordings strictly longer than one minute (60,000 ms).
pub fn needs_discard_confirm(kind: &str, duration_ms: Option<u64>) -> bool {
    matches!(CardKind::parse(kind), Some(CardKind::Video)) && duration_ms.is_some_and(|ms| ms > DISCARD_CONFIRM_MS)
}

/// Actions accepted by [`CardStack`] and `card_act` for a card kind.
pub fn allowed_actions(kind: CardKind) -> &'static [&'static str] {
    match kind {
        CardKind::Picture => &PICTURE_ACTIONS,
        CardKind::Video => &VIDEO_ACTIONS,
    }
}

/// Default visible buttons for a card kind.
pub fn default_available_actions(kind: CardKind) -> Vec<String> {
    let list: &[&str] = match kind {
        CardKind::Picture => &PICTURE_BUTTONS,
        CardKind::Video => &VIDEO_BUTTONS,
    };
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// True when `action` is allowed for `kind`.
pub fn is_valid_action(kind: CardKind, action: &str) -> bool {
    allowed_actions(kind).contains(&action)
}

/// Keeps only valid button actions for `kind`, ordered canonically.
pub fn filter_available_actions(kind: CardKind, available: &[String]) -> Vec<String> {
    let ordered: &[&str] = match kind {
        CardKind::Picture => &PICTURE_BUTTONS,
        CardKind::Video => &VIDEO_BUTTONS,
    };
    ordered
        .iter()
        .filter(|id| available.iter().any(|item| item == *id))
        .map(|id| (*id).to_owned())
        .collect()
}

/// Computes the clamped window position for slot `index` (0 is closest to the corner).
pub fn compute_position(corner: CardCorner, monitor: MonitorWorkArea, index: usize) -> CardPosition {
    let width = monitor.width.max(0);
    let height = monitor.height.max(0);
    let step = CARD_HEIGHT.saturating_add(CARD_GAP);
    let offset = (index.min(MAX_CARDS.saturating_add(8)) as i32).saturating_mul(step);

    let raw_x = match corner {
        CardCorner::TopLeft | CardCorner::BottomLeft => monitor.x.saturating_add(MARGIN),
        CardCorner::TopRight | CardCorner::BottomRight => monitor
            .x
            .saturating_add(width)
            .saturating_sub(MARGIN)
            .saturating_sub(CARD_WIDTH),
    };
    let raw_y = match corner {
        CardCorner::TopLeft | CardCorner::TopRight => monitor.y.saturating_add(MARGIN).saturating_add(offset),
        CardCorner::BottomLeft | CardCorner::BottomRight => monitor
            .y
            .saturating_add(height)
            .saturating_sub(MARGIN)
            .saturating_sub(CARD_HEIGHT)
            .saturating_sub(offset),
    };

    let max_x = monitor.x.saturating_add(width.saturating_sub(CARD_WIDTH).max(0));
    let max_y = monitor.y.saturating_add(height.saturating_sub(CARD_HEIGHT).max(0));
    CardPosition {
        x: raw_x.clamp(monitor.x, max_x),
        y: raw_y.clamp(monitor.y, max_y),
    }
}

/// Pure, bounded stack of open capture cards ordered oldest to newest.
#[derive(Debug, Default)]
pub struct CardStack {
    cards: Vec<CardEntry>,
}

impl CardStack {
    pub fn new() -> Self {
        Self { cards: Vec::new() }
    }

    pub fn cards(&self) -> &[CardEntry] {
        &self.cards
    }

    /// Returns the newest open card.
    pub fn latest(&self) -> Option<&CardEntry> {
        self.cards.last()
    }

    pub fn find(&self, take: &str) -> Option<&CardEntry> {
        self.cards.iter().find(|c| c.take == take)
    }

    /// Adds a card (or refreshes an existing card for the same take) and drops the oldest if over [`MAX_CARDS`].
    /// Dropping a card never deletes its take.
    pub fn open(
        &mut self,
        input: OpenCardInput,
        monitor: MonitorWorkArea,
        now_ms: u64,
    ) -> Result<OpenOutcome, FfError> {
        if !valid_take_id(&input.take) {
            return Err(FfError::invalid("invalid take identifier"));
        }
        self.advance_timers(now_ms);

        let mut replaced = None;
        let mut evicted = None;
        if let Some(pos) = self.cards.iter().position(|c| c.take == input.take) {
            replaced = Some(self.cards.remove(pos));
        } else if self.cards.len() >= MAX_CARDS {
            evicted = Some(self.cards.remove(0));
        }

        let slot = self.next_free_slot();
        let label = CARD_LABELS.get(slot).copied().unwrap_or(CARD_LABELS[0]).to_owned();
        let available_actions = filter_available_actions(input.kind, &input.available_actions);
        let confirm = needs_discard_confirm(input.kind.as_str(), input.duration_ms);
        let title = sanitize_title(&input.title, input.kind);
        let token = input.token.unwrap_or_default();

        let entry = CardEntry {
            slot,
            label,
            take: input.take,
            kind: input.kind,
            title,
            duration_ms: input.duration_ms,
            width: input.width,
            height: input.height,
            available_actions,
            token,
            corner: input.corner,
            x: monitor.x,
            y: monitor.y,
            remaining_ms: input.close_after_ms,
            hovered: false,
            focused: false,
            needs_discard_confirm: confirm,
            confirming_discard: false,
            last_tick_ms: now_ms,
            monitor,
        };
        self.cards.push(entry);
        self.relayout();

        let opened = self
            .cards
            .last()
            .cloned()
            .ok_or_else(|| FfError::invalid("capture card could not be stored"))?;
        Ok(OpenOutcome {
            opened,
            evicted,
            replaced,
        })
    }

    /// Removes the card matching a take id or window label without deleting any take.
    pub fn close(&mut self, take_or_label: &str) -> Option<CardEntry> {
        let pos = self
            .cards
            .iter()
            .position(|c| c.take == take_or_label || c.label == take_or_label)?;
        let removed = self.cards.remove(pos);
        self.relayout();
        Some(removed)
    }

    /// Updates pointer hover state and pauses or resumes the countdown timer.
    pub fn set_hover(&mut self, take: &str, hovered: bool, now_ms: u64) -> Result<CardEntry, FfError> {
        self.advance_timers(now_ms);
        let card = self
            .cards
            .iter_mut()
            .find(|c| c.take == take)
            .ok_or_else(|| FfError::invalid("capture card is not open"))?;
        card.hovered = hovered;
        card.last_tick_ms = now_ms;
        Ok(card.clone())
    }

    /// Updates keyboard focus state and pauses or resumes the countdown timer.
    pub fn set_focus(&mut self, take: &str, focused: bool, now_ms: u64) -> Result<CardEntry, FfError> {
        self.advance_timers(now_ms);
        let card = self
            .cards
            .iter_mut()
            .find(|c| c.take == take)
            .ok_or_else(|| FfError::invalid("capture card is not open"))?;
        card.focused = focused;
        card.last_tick_ms = now_ms;
        Ok(card.clone())
    }

    /// Marks whether a card is awaiting inline confirmation before discarding.
    pub fn set_confirming_discard(&mut self, take: &str, confirming: bool) -> Result<CardEntry, FfError> {
        let card = self
            .cards
            .iter_mut()
            .find(|c| c.take == take)
            .ok_or_else(|| FfError::invalid("capture card is not open"))?;
        card.confirming_discard = confirming;
        Ok(card.clone())
    }

    /// Checks whether `action` is allowed for an open card and returns `(kind, needs_confirm)`.
    pub fn validate_action(&self, take: &str, action: &str) -> Result<(CardKind, bool), FfError> {
        if !valid_take_id(take) {
            return Err(FfError::invalid("invalid take identifier"));
        }
        let card = self
            .find(take)
            .ok_or_else(|| FfError::invalid("capture card is not open"))?;
        if !is_valid_action(card.kind, action) {
            return Err(FfError::invalid("that card action is not available"));
        }
        Ok((card.kind, card.needs_discard_confirm))
    }

    /// Advances active timers to `now_ms`, removes expired cards, and returns them without deleting takes.
    pub fn expired_cards(&mut self, now_ms: u64) -> Vec<CardEntry> {
        self.advance_timers(now_ms);
        let mut expired = Vec::new();
        let mut kept = Vec::with_capacity(self.cards.len());
        for card in self.cards.drain(..) {
            if card.remaining_ms == 0 && !card.hovered && !card.focused {
                expired.push(card);
            } else {
                kept.push(card);
            }
        }
        self.cards = kept;
        if !expired.is_empty() {
            self.relayout();
        }
        expired
    }

    fn advance_timers(&mut self, now_ms: u64) {
        for card in &mut self.cards {
            if !card.hovered && !card.focused {
                let elapsed = now_ms.saturating_sub(card.last_tick_ms);
                card.remaining_ms = card.remaining_ms.saturating_sub(elapsed);
            }
            card.last_tick_ms = now_ms;
        }
    }

    fn next_free_slot(&self) -> usize {
        for slot in 0..MAX_CARDS {
            if !self.cards.iter().any(|c| c.slot == slot) {
                return slot;
            }
        }
        0
    }

    fn relayout(&mut self) {
        let mut counts: Vec<(MonitorWorkArea, CardCorner, usize)> = Vec::new();
        for card in self.cards.iter_mut().rev() {
            let index = if let Some(entry) = counts
                .iter_mut()
                .find(|(m, c, _)| *m == card.monitor && *c == card.corner)
            {
                let i = entry.2;
                entry.2 += 1;
                i
            } else {
                counts.push((card.monitor, card.corner, 1));
                0
            };
            let pos = compute_position(card.corner, card.monitor, index);
            card.x = pos.x;
            card.y = pos.y;
        }
    }
}

/// The corner and time from the settings. Unknown values keep the usual ones.
fn chosen(broker: &Broker) -> (CardCorner, u64) {
    let Ok(Reply::Json(settings)) = broker.run(Command::Settings) else {
        return (CardCorner::default(), AUTO_CLOSE_MS);
    };
    choice(&settings["capture"])
}

fn choice(capture: &serde_json::Value) -> (CardCorner, u64) {
    (
        capture["cardCorner"]
            .as_str()
            .and_then(CardCorner::parse)
            .unwrap_or_default(),
        capture["cardSeconds"]
            .as_u64()
            .filter(|s| (1..=60).contains(s))
            .map_or(AUTO_CLOSE_MS, |s| s * 1000),
    )
}

/// Managed Tauri state for the capture notification card stack.
pub struct CardState {
    stack: Mutex<CardStack>,
    origin: Instant,
}

impl Default for CardState {
    fn default() -> Self {
        Self {
            stack: Mutex::new(CardStack::new()),
            origin: Instant::now(),
        }
    }
}

impl CardState {
    pub fn monotonic_ms(&self) -> u64 {
        self.origin.elapsed().as_millis().min(u64::MAX as u128) as u64
    }

    pub fn snapshot(&self) -> Vec<CardEntry> {
        self.stack.lock().unwrap_or_else(|e| e.into_inner()).cards().to_vec()
    }

    /// Opens or updates a capture card using default available actions for its kind.
    pub fn open(&self, app: &AppHandle, broker: &Broker, ask: &CardOpenAsk) -> Result<bool, FfError> {
        self.open_with_actions(app, broker, ask, None)
    }

    /// Opens or updates a capture card with an optional caller-filtered list of available actions.
    pub fn open_with_actions(
        &self,
        app: &AppHandle,
        broker: &Broker,
        ask: &CardOpenAsk,
        available: Option<&[String]>,
    ) -> Result<bool, FfError> {
        let take = ask
            .take
            .as_deref()
            .ok_or_else(|| FfError::invalid("choose a take to show"))?;
        if !valid_take_id(take) {
            return Err(FfError::invalid("invalid take identifier"));
        }
        let info = find_take_info(broker, take)?;
        let actions = available
            .map(|list| filter_available_actions(info.kind, list))
            .unwrap_or_else(|| default_available_actions(info.kind));
        let monitor = current_monitor_area(app);
        let (corner, close_after_ms) = chosen(broker);
        let now_ms = self.monotonic_ms();

        let (outcome, all_cards) = {
            let mut stack = self.stack.lock().unwrap_or_else(|e| e.into_inner());
            let outcome = stack.open(
                OpenCardInput {
                    take: take.to_owned(),
                    kind: info.kind,
                    title: info.title,
                    duration_ms: info.duration_ms,
                    width: info.width,
                    height: info.height,
                    available_actions: actions,
                    token: ask.token.clone(),
                    corner,
                    close_after_ms,
                },
                monitor,
                now_ms,
            )?;
            (outcome, stack.cards().to_vec())
        };

        if let Some(evicted) = &outcome.evicted {
            if evicted.label != outcome.opened.label {
                close_window(app, &evicted.label);
            }
        }
        show_or_update_window(app, &outcome.opened)?;
        sync_positions_and_emit(app, &all_cards);
        Ok(true)
    }

    /// Handles a card button, hover/focus timer control, discard confirmation, or close action.
    pub fn act(&self, app: &AppHandle, broker: &Broker, ask: &CardActAsk) -> Result<(), FfError> {
        let now_ms = self.monotonic_ms();
        let target_take = match ask.take.as_deref() {
            Some(take) => {
                if !valid_take_id(take) {
                    return Err(FfError::invalid("invalid take identifier"));
                }
                take.to_owned()
            }
            None => self
                .stack
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .latest()
                .map(|c| c.take.clone())
                .ok_or_else(|| FfError::invalid("no capture card is open"))?,
        };

        let (kind, needs_confirm, token, already_confirming) = {
            let stack = self.stack.lock().unwrap_or_else(|e| e.into_inner());
            let (kind, needs_confirm) = stack.validate_action(&target_take, ask.action.as_str())?;
            let card = stack
                .find(&target_take)
                .ok_or_else(|| FfError::invalid("capture card is not open"))?;
            (kind, needs_confirm, card.token.clone(), card.confirming_discard)
        };

        match ask.action.as_str() {
            "close" => {
                self.remove_and_close(app, &target_take);
                Ok(())
            }
            "hover" => {
                let updated =
                    self.stack
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .set_hover(&target_take, true, now_ms)?;
                emit_card_update(app, &updated);
                Ok(())
            }
            "leave" => {
                let updated =
                    self.stack
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .set_hover(&target_take, false, now_ms)?;
                emit_card_update(app, &updated);
                Ok(())
            }
            "focus" => {
                let updated =
                    self.stack
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .set_focus(&target_take, true, now_ms)?;
                emit_card_update(app, &updated);
                Ok(())
            }
            "blur" => {
                let updated =
                    self.stack
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .set_focus(&target_take, false, now_ms)?;
                emit_card_update(app, &updated);
                Ok(())
            }
            "discard" => {
                let confirmed = ask.name.as_deref() == Some("confirmed") || already_confirming;
                if needs_confirm && !confirmed {
                    let updated = self
                        .stack
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .set_confirming_discard(&target_take, true)?;
                    emit_card_update(app, &updated);
                    return Err(FfError::invalid("confirm discard for this recording"));
                }
                let step = serde_json::json!({
                    "step": "drop",
                    "take": target_take,
                    "release": true,
                });
                broker.take(&step.to_string(), &[])?;
                self.remove_and_close(app, &target_take);
                emit_main_action(app, "discard", &target_take, &token, ask.name.as_deref(), false);
                Ok(())
            }
            "copy" if kind == CardKind::Picture => {
                let step = serde_json::json!({
                    "step": "copy",
                    "take": target_take,
                    "file": false,
                });
                broker.take(&step.to_string(), &[])?;
                self.remove_and_close(app, &target_take);
                emit_main_action(app, "copy", &target_take, &token, ask.name.as_deref(), false);
                Ok(())
            }
            "save" => {
                let mut step = serde_json::json!({
                    "step": "save",
                    "take": target_take,
                });
                if let Some(name) = ask.name.as_deref().filter(|s| !s.is_empty()) {
                    step["name"] = serde_json::Value::String(name.to_owned());
                }
                broker.take(&step.to_string(), &[])?;
                self.remove_and_close(app, &target_take);
                emit_main_action(app, "save", &target_take, &token, ask.name.as_deref(), false);
                Ok(())
            }
            "pin" => {
                self.remove_and_close(app, &target_take);
                emit_main_action(app, "pin", &target_take, &token, ask.name.as_deref(), false);
                Ok(())
            }
            other => {
                self.remove_and_close(app, &target_take);
                emit_main_action(app, other, &target_take, &token, ask.name.as_deref(), true);
                Ok(())
            }
        }
    }

    /// Moves keyboard focus to the newest open card without closing or deleting anything.
    pub fn focus_latest(&self, app: &AppHandle) -> bool {
        let now_ms = self.monotonic_ms();
        let target = {
            let stack = self.stack.lock().unwrap_or_else(|e| e.into_inner());
            stack.latest().map(|c| (c.take.clone(), c.label.clone()))
        };
        let Some((take, label)) = target else {
            return false;
        };
        let Some(win) = app.get_webview_window(&label) else {
            return false;
        };
        let _ = win.show();
        let _ = win.set_focus();
        let updated = self
            .stack
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_focus(&take, true, now_ms)
            .ok();
        if let Some(entry) = updated {
            emit_card_update(app, &entry);
        }
        true
    }

    /// Closes cards whose auto-close countdown has elapsed while neither hovered nor focused.
    pub fn tick(&self, app: &AppHandle, now_ms: u64) -> Vec<CardEntry> {
        let (expired, remaining) = {
            let mut stack = self.stack.lock().unwrap_or_else(|e| e.into_inner());
            let expired = stack.expired_cards(now_ms);
            let remaining = if expired.is_empty() {
                Vec::new()
            } else {
                stack.cards().to_vec()
            };
            (expired, remaining)
        };
        for card in &expired {
            close_window(app, &card.label);
        }
        if !expired.is_empty() {
            sync_positions_and_emit(app, &remaining);
        }
        expired
    }

    fn remove_and_close(&self, app: &AppHandle, take: &str) {
        let (removed, remaining) = {
            let mut stack = self.stack.lock().unwrap_or_else(|e| e.into_inner());
            let removed = stack.close(take);
            let remaining = stack.cards().to_vec();
            (removed, remaining)
        };
        if let Some(card) = removed {
            close_window(app, &card.label);
            sync_positions_and_emit(app, &remaining);
        }
    }
}

struct TakeInfo {
    kind: CardKind,
    title: String,
    duration_ms: Option<u64>,
    width: u32,
    height: u32,
}

fn find_take_info(broker: &Broker, take: &str) -> Result<TakeInfo, FfError> {
    let raw = broker.take(r#"{"step":"list"}"#, &[])?;
    let items = raw
        .as_array()
        .ok_or_else(|| FfError::invalid("capture list could not be read"))?;
    let item = items
        .iter()
        .find(|entry| entry.get("take").and_then(|v| v.as_str()) == Some(take))
        .ok_or_else(|| FfError::invalid("that take could not be found"))?;
    let kind_raw = item
        .get("kind")
        .and_then(|v| v.as_str())
        .or_else(|| item.get("made").and_then(|v| v.as_str()))
        .unwrap_or("picture");
    let kind = CardKind::parse(kind_raw).unwrap_or(CardKind::Picture);
    let title = item
        .get("title")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| item.get("label").and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_owned();
    let duration_ms = match kind {
        CardKind::Video => item.get("durationMs").and_then(|v| v.as_u64()),
        CardKind::Picture => None,
    };
    let width = item
        .get("width")
        .and_then(|v| v.as_u64())
        .unwrap_or(0)
        .min(u32::MAX as u64) as u32;
    let height = item
        .get("height")
        .and_then(|v| v.as_u64())
        .unwrap_or(0)
        .min(u32::MAX as u64) as u32;
    Ok(TakeInfo {
        kind,
        title: sanitize_title(&title, kind),
        duration_ms,
        width,
        height,
    })
}

fn sanitize_title(raw: &str, kind: CardKind) -> String {
    let trimmed: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_TITLE_CHARS)
        .collect();
    if trimmed.is_empty() {
        match kind {
            CardKind::Picture => "Picture".to_owned(),
            CardKind::Video => "Recording".to_owned(),
        }
    } else {
        trimmed
    }
}

fn current_monitor_area(app: &AppHandle) -> MonitorWorkArea {
    let monitor = app
        .get_webview_window("main")
        .and_then(|w| w.current_monitor().ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    if let Some(m) = monitor {
        let scale = if m.scale_factor().is_finite() && m.scale_factor() > 0.0 {
            m.scale_factor()
        } else {
            1.0
        };
        let pos = m.position();
        let sz = m.size();
        return MonitorWorkArea {
            x: (pos.x as f64 / scale).round() as i32,
            y: (pos.y as f64 / scale).round() as i32,
            width: (sz.width as f64 / scale).round().clamp(1.0, i32::MAX as f64) as i32,
            height: (sz.height as f64 / scale).round().clamp(1.0, i32::MAX as f64) as i32,
        };
    }
    MonitorWorkArea {
        x: 0,
        y: 0,
        width: 1440,
        height: 900,
    }
}

fn encode_query_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    out
}

fn card_url(entry: &CardEntry) -> String {
    let actions = entry.available_actions.join(",");
    let duration = entry.duration_ms.map(|d| d.to_string()).unwrap_or_default();
    let confirm = if entry.needs_discard_confirm { "1" } else { "0" };
    format!(
        "index.html?window=capture-card&slot={}&take={}&kind={}&title={}&durationMs={}&width={}&height={}&actions={}&token={}&confirm={}",
        entry.slot,
        entry.take,
        entry.kind.as_str(),
        encode_query_value(&entry.title),
        duration,
        entry.width,
        entry.height,
        encode_query_value(&actions),
        encode_query_value(&entry.token),
        confirm,
    )
}

fn show_or_update_window(app: &AppHandle, entry: &CardEntry) -> Result<(), FfError> {
    if let Some(win) = app.get_webview_window(&entry.label) {
        let _ = win.set_position(tauri::LogicalPosition::new(entry.x as f64, entry.y as f64));
        let _ = win.show();
        emit_card_update(app, entry);
        return Ok(());
    }
    let url = WebviewUrl::App(card_url(entry).into());
    let win = WebviewWindowBuilder::new(app, &entry.label, url)
        .title("Capture card")
        .inner_size(CARD_WIDTH as f64, CARD_HEIGHT as f64)
        .position(entry.x as f64, entry.y as f64)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(true)
        .build()
        .map_err(|_| FfError::invalid("the capture card window is not available"))?;
    attach_window_events(app.clone(), &win, entry.label.clone(), entry.take.clone());
    Ok(())
}

fn attach_window_events(app: AppHandle, win: &WebviewWindow, label: String, take: String) {
    win.on_window_event(move |event| {
        let Some(state) = app.try_state::<CardState>() else {
            return;
        };
        match event {
            WindowEvent::Destroyed => {
                let remaining = {
                    let mut stack = state.stack.lock().unwrap_or_else(|e| e.into_inner());
                    stack.close(&label);
                    stack.cards().to_vec()
                };
                sync_positions_and_emit(&app, &remaining);
            }
            WindowEvent::Focused(focused) => {
                let now_ms = state.monotonic_ms();
                let updated = state
                    .stack
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .set_focus(&take, *focused, now_ms)
                    .ok();
                if let Some(card) = updated {
                    emit_card_update(&app, &card);
                }
            }
            _ => {}
        }
    });
}

fn close_window(app: &AppHandle, label: &str) {
    if let Some(win) = app.get_webview_window(label) {
        let _ = win.close();
    }
}

fn sync_positions_and_emit(app: &AppHandle, cards: &[CardEntry]) {
    for card in cards {
        if let Some(win) = app.get_webview_window(&card.label) {
            let _ = win.set_position(tauri::LogicalPosition::new(card.x as f64, card.y as f64));
        }
        emit_card_update(app, card);
    }
}

fn emit_card_update(app: &AppHandle, card: &CardEntry) {
    let _ = app.emit_to(&card.label, CARD_UPDATE_EVENT, card);
}

fn emit_main_action(app: &AppHandle, action: &str, take: &str, token: &str, name: Option<&str>, show_main: bool) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.emit(
            CARD_ACTION_EVENT,
            serde_json::json!({
                "action": action,
                "take": take,
                "token": token,
                "name": name,
            }),
        );
        if show_main {
            let _ = main.show();
            let _ = main.unminimize();
            let _ = main.set_focus();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAKE_1: &str = "00000000000000000000000000000001";
    const TAKE_2: &str = "00000000000000000000000000000002";
    const TAKE_3: &str = "00000000000000000000000000000003";
    const TAKE_4: &str = "00000000000000000000000000000004";

    /// Remaining auto-close milliseconds at `now_ms` without mutating the card.
    fn remaining_ms(card: &CardEntry, now_ms: u64) -> u64 {
        if card.hovered || card.focused {
            return card.remaining_ms;
        }
        card.remaining_ms
            .saturating_sub(now_ms.saturating_sub(card.last_tick_ms))
    }

    #[test]
    fn the_corner_and_time_come_from_the_settings() {
        let read = |v| choice(&v);
        assert_eq!(
            read(serde_json::json!({"cardCorner": "top-left", "cardSeconds": 12})),
            (CardCorner::TopLeft, 12_000)
        );
        for odd in [
            serde_json::json!({}),
            serde_json::json!({"cardCorner": "middle", "cardSeconds": 0}),
        ] {
            assert_eq!(read(odd), (CardCorner::BottomRight, AUTO_CLOSE_MS));
        }
    }

    fn standard_monitor() -> MonitorWorkArea {
        MonitorWorkArea {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        }
    }

    fn picture_input(take: &str, corner: CardCorner) -> OpenCardInput {
        OpenCardInput {
            take: take.to_owned(),
            kind: CardKind::Picture,
            title: format!("Shot {}", &take[take.len().saturating_sub(2)..]),
            duration_ms: None,
            width: 800,
            height: 600,
            available_actions: default_available_actions(CardKind::Picture),
            token: None,
            corner,
            close_after_ms: AUTO_CLOSE_MS,
        }
    }

    fn video_input(take: &str, duration_ms: u64, corner: CardCorner) -> OpenCardInput {
        OpenCardInput {
            take: take.to_owned(),
            kind: CardKind::Video,
            title: format!("Clip {}", &take[30..]),
            duration_ms: Some(duration_ms),
            width: 1280,
            height: 720,
            available_actions: default_available_actions(CardKind::Video),
            token: None,
            corner,
            close_after_ms: AUTO_CLOSE_MS,
        }
    }

    #[test]
    fn opening_a_fourth_card_evicts_the_oldest_and_keeps_at_most_three() {
        let mut stack = CardStack::new();
        let monitor = standard_monitor();

        assert!(stack
            .open(picture_input(TAKE_1, CardCorner::BottomRight), monitor, 0)
            .unwrap()
            .evicted
            .is_none());
        assert!(stack
            .open(picture_input(TAKE_2, CardCorner::BottomRight), monitor, 100)
            .unwrap()
            .evicted
            .is_none());
        assert!(stack
            .open(picture_input(TAKE_3, CardCorner::BottomRight), monitor, 200)
            .unwrap()
            .evicted
            .is_none());
        assert_eq!(stack.cards().len(), MAX_CARDS);

        let fourth = stack
            .open(picture_input(TAKE_4, CardCorner::BottomRight), monitor, 300)
            .unwrap();
        assert_eq!(stack.cards().len(), MAX_CARDS);
        assert_eq!(fourth.evicted.as_ref().map(|c| c.take.as_str()), Some(TAKE_1));
        assert!(stack.find(TAKE_1).is_none());
        assert_eq!(stack.latest().map(|c| c.take.as_str()), Some(TAKE_4));
        assert_eq!(
            stack.cards().iter().map(|c| c.take.as_str()).collect::<Vec<_>>(),
            vec![TAKE_2, TAKE_3, TAKE_4]
        );
    }

    #[test]
    fn all_four_corners_position_cards_inside_standard_and_offset_monitors() {
        let standard = standard_monitor();
        assert_eq!(
            compute_position(CardCorner::TopLeft, standard, 0),
            CardPosition { x: MARGIN, y: MARGIN }
        );
        assert_eq!(
            compute_position(CardCorner::TopRight, standard, 0),
            CardPosition {
                x: 1920 - MARGIN - CARD_WIDTH,
                y: MARGIN,
            }
        );
        assert_eq!(
            compute_position(CardCorner::BottomLeft, standard, 0),
            CardPosition {
                x: MARGIN,
                y: 1080 - MARGIN - CARD_HEIGHT,
            }
        );
        assert_eq!(
            compute_position(CardCorner::BottomRight, standard, 0),
            CardPosition {
                x: 1920 - MARGIN - CARD_WIDTH,
                y: 1080 - MARGIN - CARD_HEIGHT,
            }
        );

        let second = compute_position(CardCorner::BottomRight, standard, 1);
        assert_eq!(second.y, 1080 - MARGIN - CARD_HEIGHT - (CARD_HEIGHT + CARD_GAP));

        let top_second = compute_position(CardCorner::TopLeft, standard, 1);
        assert_eq!(top_second.y, MARGIN + CARD_HEIGHT + CARD_GAP);

        let offset = MonitorWorkArea {
            x: -1440,
            y: -200,
            width: 1440,
            height: 900,
        };
        assert_eq!(
            compute_position(CardCorner::TopLeft, offset, 0),
            CardPosition {
                x: -1440 + MARGIN,
                y: -200 + MARGIN,
            }
        );
        assert_eq!(
            compute_position(CardCorner::BottomRight, offset, 0),
            CardPosition {
                x: -MARGIN - CARD_WIDTH,
                y: 700 - MARGIN - CARD_HEIGHT,
            }
        );

        let tiny = MonitorWorkArea {
            x: 10,
            y: 20,
            width: 200,
            height: 80,
        };
        assert_eq!(
            compute_position(CardCorner::BottomRight, tiny, 2),
            CardPosition { x: 10, y: 20 }
        );
    }

    #[test]
    fn auto_close_runs_for_six_seconds_and_pauses_while_hovered_or_focused() {
        let mut stack = CardStack::new();
        stack
            .open(
                picture_input(TAKE_1, CardCorner::BottomRight),
                standard_monitor(),
                1_000,
            )
            .unwrap();

        assert!(stack.expired_cards(3_500).is_empty());
        let card = stack.find(TAKE_1).unwrap();
        assert_eq!(remaining_ms(card, 3_500), 3_500);

        stack.set_hover(TAKE_1, true, 3_500).unwrap();
        assert!(stack.expired_cards(20_000).is_empty());
        assert_eq!(stack.find(TAKE_1).unwrap().remaining_ms, 3_500);

        stack.set_focus(TAKE_1, true, 20_000).unwrap();
        stack.set_hover(TAKE_1, false, 21_000).unwrap();
        assert!(stack.expired_cards(30_000).is_empty());
        assert_eq!(stack.find(TAKE_1).unwrap().remaining_ms, 3_500);

        stack.set_focus(TAKE_1, false, 30_000).unwrap();
        assert!(stack.expired_cards(33_499).is_empty());
        let expired = stack.expired_cards(33_500);
        assert_eq!(expired.len(), 1);
        assert_eq!(expired[0].take, TAKE_1);
        assert!(stack.cards().is_empty());
    }

    #[test]
    fn discard_asks_confirmation_only_for_recordings_longer_than_one_minute() {
        assert!(!needs_discard_confirm("picture", None));
        assert!(!needs_discard_confirm("picture", Some(120_000)));
        assert!(!needs_discard_confirm("video", None));
        assert!(!needs_discard_confirm("video", Some(59_999)));
        assert!(!needs_discard_confirm("video", Some(60_000)));
        assert!(needs_discard_confirm("video", Some(60_001)));
        assert!(needs_discard_confirm("recording", Some(90_000)));

        let mut stack = CardStack::new();
        stack
            .open(
                video_input(TAKE_1, 60_000, CardCorner::BottomRight),
                standard_monitor(),
                0,
            )
            .unwrap();
        assert!(!stack.find(TAKE_1).unwrap().needs_discard_confirm);
        stack
            .open(
                video_input(TAKE_2, 60_001, CardCorner::BottomRight),
                standard_monitor(),
                0,
            )
            .unwrap();
        assert!(stack.find(TAKE_2).unwrap().needs_discard_confirm);
    }

    #[test]
    fn unknown_actions_and_invalid_take_ids_are_rejected() {
        let mut stack = CardStack::new();
        let err = stack.open(
            picture_input("not-a-valid-take", CardCorner::BottomRight),
            standard_monitor(),
            0,
        );
        assert!(err.is_err());

        stack
            .open(picture_input(TAKE_1, CardCorner::BottomRight), standard_monitor(), 0)
            .unwrap();
        for ok in [
            "copy", "save", "mark", "pin", "text", "discard", "close", "hover", "leave", "focus", "blur",
        ] {
            assert!(stack.validate_action(TAKE_1, ok).is_ok(), "{ok}");
        }
        for bad in ["play", "studio", "gif", "exec", "delete-file", ""] {
            assert!(stack.validate_action(TAKE_1, bad).is_err(), "{bad}");
        }

        stack
            .open(
                video_input(TAKE_2, 5_000, CardCorner::BottomRight),
                standard_monitor(),
                0,
            )
            .unwrap();
        for ok in [
            "play", "save", "studio", "gif", "discard", "close", "hover", "leave", "focus", "blur",
        ] {
            assert!(stack.validate_action(TAKE_2, ok).is_ok(), "{ok}");
        }
        for bad in ["copy", "mark", "pin", "text", "exec", ""] {
            assert!(stack.validate_action(TAKE_2, bad).is_err(), "{bad}");
        }
        assert!(stack.validate_action("../escape", "close").is_err());
    }

    #[test]
    fn closing_a_card_leaves_remaining_cards_aligned_in_the_corner() {
        let mut stack = CardStack::new();
        let monitor = standard_monitor();
        stack
            .open(picture_input(TAKE_1, CardCorner::BottomRight), monitor, 0)
            .unwrap();
        stack
            .open(picture_input(TAKE_2, CardCorner::BottomRight), monitor, 10)
            .unwrap();
        assert_eq!(
            stack.find(TAKE_2).unwrap().y,
            compute_position(CardCorner::BottomRight, monitor, 0).y
        );
        assert_eq!(
            stack.find(TAKE_1).unwrap().y,
            compute_position(CardCorner::BottomRight, monitor, 1).y
        );

        assert!(stack.close(TAKE_2).is_some());
        assert_eq!(
            stack.find(TAKE_1).unwrap().y,
            compute_position(CardCorner::BottomRight, monitor, 0).y
        );
    }

    #[test]
    fn card_urls_carry_only_safe_query_fields_and_filter_unavailable_actions() {
        let filtered = filter_available_actions(
            CardKind::Picture,
            &["text".into(), "copy".into(), "play".into(), "unknown".into()],
        );
        assert_eq!(filtered, vec!["copy", "text"]);
        assert_eq!(encode_query_value("Hello / world?"), "Hello%20%2F%20world%3F");
    }
}
