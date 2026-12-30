/** Pure state, layout, timer, and action helpers for small capture notification cards. */

export const MAX_CARDS = 3;
export const AUTO_CLOSE_MS = 6000;
export const DISCARD_CONFIRM_MS = 60_000;
export const MARGIN = 16;
export const CARD_GAP = 10;
export const CARD_WIDTH = 320;
export const CARD_HEIGHT = 128;

export type CardCorner = 'top-left' | 'top-right' | 'bottom-left' | 'bottom-right';
export type CardKind = 'picture' | 'video';
export type CardActionId = 'copy' | 'save' | 'mark' | 'pin' | 'text' | 'play' | 'studio' | 'gif' | 'discard';

export interface CardActionDef {
  id: CardActionId;
  label: string;
  title: string;
  primary?: boolean;
  danger?: boolean;
}

export interface CardItem {
  take: string;
  kind: CardKind;
  title: string;
  durationMs?: number;
  width?: number;
  height?: number;
  token?: string;
  slot?: number;
  label?: string;
  availableActions: readonly string[];
  corner?: CardCorner;
  confirmingDiscard?: boolean;
}

export interface CardTimer {
  remainingMs: number;
  startedAt: number | null;
  hovered: boolean;
  focused: boolean;
}

export interface CardMonitor {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface CardSize {
  width: number;
  height: number;
}

export interface CardPoint {
  x: number;
  y: number;
}

const PICTURE_ACTIONS: readonly CardActionDef[] = [
  { id: 'copy', label: 'Copy', title: 'Copy picture', primary: true },
  { id: 'save', label: 'Save', title: 'Save picture' },
  { id: 'mark', label: 'Mark', title: 'Annotate picture' },
  { id: 'pin', label: 'Pin', title: 'Pin picture on screen' },
  { id: 'text', label: 'Text', title: 'Copy text from picture' },
  { id: 'discard', label: 'Discard', title: 'Discard picture', danger: true },
];

const VIDEO_ACTIONS: readonly CardActionDef[] = [
  { id: 'play', label: 'Play', title: 'Play recording', primary: true },
  { id: 'save', label: 'Save', title: 'Save recording' },
  { id: 'studio', label: 'Studio', title: 'Open in studio' },
  { id: 'gif', label: 'GIF', title: 'Export as GIF' },
  { id: 'discard', label: 'Discard', title: 'Discard recording', danger: true },
];

const TAKE_ID_PATTERN = /^[0-9a-fA-F]{32}$/;
const PREVIEW_HANDLE_PATTERN = /^(?:take\/[0-9a-fA-F]{32}\/preview|still\/[0-9a-fA-F]{32})$/;

/** Visible actions in canonical order, hiding any action not included in `available`. */
export function actionsFor(kind: CardKind, available: readonly string[]): CardActionDef[] {
  const allowed = new Set(available);
  const base = kind === 'video' ? VIDEO_ACTIONS : PICTURE_ACTIONS;
  return base.filter((action) => allowed.has(action.id));
}

/** True only for recordings strictly longer than one minute (60,000 ms). */
export function needsDiscardConfirm(item: Pick<CardItem, 'kind' | 'durationMs'>): boolean {
  return item.kind === 'video' && typeof item.durationMs === 'number' && item.durationMs > DISCARD_CONFIRM_MS;
}

/** Starts a new countdown timer running from `now`. */
export function createTimer(now: number, durationMs: number = AUTO_CLOSE_MS): CardTimer {
  return {
    remainingMs: Math.max(0, durationMs),
    startedAt: now,
    hovered: false,
    focused: false,
  };
}

/** Milliseconds left before the card closes automatically. */
export function remainingMs(timer: CardTimer, now: number): number {
  if (timer.hovered || timer.focused || timer.startedAt === null) {
    return Math.max(0, timer.remainingMs);
  }
  const elapsed = Math.max(0, now - timer.startedAt);
  return Math.max(0, timer.remainingMs - elapsed);
}

/** Pauses the countdown timer while the pointer or keyboard focus is on the card. */
export function pauseTimer(timer: CardTimer, now: number, reason: 'hover' | 'focus'): CardTimer {
  const left = remainingMs(timer, now);
  return {
    remainingMs: left,
    startedAt: null,
    hovered: reason === 'hover' ? true : timer.hovered,
    focused: reason === 'focus' ? true : timer.focused,
  };
}

/** Resumes the countdown timer once neither pointer nor keyboard focus remains on the card. */
export function resumeTimer(timer: CardTimer, now: number, reason: 'hover' | 'focus'): CardTimer {
  const hovered = reason === 'hover' ? false : timer.hovered;
  const focused = reason === 'focus' ? false : timer.focused;
  const left = remainingMs(timer, now);
  if (hovered || focused) {
    return {
      remainingMs: left,
      startedAt: null,
      hovered,
      focused,
    };
  }
  return {
    remainingMs: left,
    startedAt: now,
    hovered: false,
    focused: false,
  };
}

/** True when the card timer has reached zero while neither hovered nor focused. */
export function isExpired(timer: CardTimer, now: number): boolean {
  return !timer.hovered && !timer.focused && remainingMs(timer, now) === 0;
}

/** Appends or refreshes a card and keeps only the newest `max` entries (never deleting takes). */
export function stackCards<T extends { take: string }>(cards: readonly T[], next: T, max: number = MAX_CARDS): T[] {
  if (max <= 0) return [];
  const filtered = cards.filter((item) => item.take !== next.take);
  const merged = [...filtered, next];
  return merged.length > max ? merged.slice(merged.length - max) : merged;
}

/** Clamped window position on `monitor` for stack slot `index` (0 is closest to the corner). */
export function cardPosition(
  corner: CardCorner,
  monitor: CardMonitor,
  index: number,
  size: CardSize = { width: CARD_WIDTH, height: CARD_HEIGHT },
  margin: number = MARGIN,
  gap: number = CARD_GAP,
): CardPoint {
  const safeIndex = Math.max(0, Math.floor(index));
  const width = Math.max(0, monitor.width);
  const height = Math.max(0, monitor.height);
  const offset = safeIndex * (size.height + gap);

  const rawX = corner === 'top-left' || corner === 'bottom-left' ? monitor.x + margin : monitor.x + width - margin - size.width;
  const rawY =
    corner === 'top-left' || corner === 'top-right'
      ? monitor.y + margin + offset
      : monitor.y + height - margin - size.height - offset;

  const maxX = monitor.x + Math.max(0, width - size.width);
  const maxY = monitor.y + Math.max(0, height - size.height);
  return {
    x: Math.min(Math.max(rawX, monitor.x), maxX),
    y: Math.min(Math.max(rawY, monitor.y), maxY),
  };
}

/** Returns a safe opaque preview handle, never a file path. */
export function previewHandleFor(item: Pick<CardItem, 'take' | 'token'>): string | null {
  if (item.token && PREVIEW_HANDLE_PATTERN.test(item.token)) return item.token;
  if (TAKE_ID_PATTERN.test(item.take)) return `take/${item.take}/preview`;
  return null;
}

/** Compact duration label (`MM:SS` or `HH:MM:SS`). */
export function formatCardDuration(ms?: number): string {
  if (typeof ms !== 'number' || !Number.isFinite(ms) || ms < 0) return '';
  const totalSeconds = Math.floor(ms / 1000);
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  const pad = (value: number) => String(value).padStart(2, '0');
  const rest = `${pad(minutes)}:${pad(seconds)}`;
  return hours > 0 ? `${pad(hours)}:${rest}` : rest;
}

/** Reads initial card state from safe URL query parameters. */
export function cardFromSearch(search: string): CardItem | null {
  const query = new URLSearchParams(search);
  const take = query.get('take') ?? '';
  if (!TAKE_ID_PATTERN.test(take)) return null;
  const kind: CardKind = query.get('kind') === 'video' ? 'video' : 'picture';
  const title = query.get('title') || (kind === 'video' ? 'Recording' : 'Picture');
  const rawDuration = query.get('durationMs');
  const parsedDuration = rawDuration ? Number(rawDuration) : NaN;
  const durationMs = Number.isFinite(parsedDuration) && parsedDuration >= 0 ? parsedDuration : undefined;
  const rawWidth = Number(query.get('width'));
  const rawHeight = Number(query.get('height'));
  const rawSlot = Number(query.get('slot'));
  const rawActions = query.get('actions') ?? '';
  const availableActions = rawActions
    .split(',')
    .map((id) => id.trim())
    .filter(Boolean);
  const token = query.get('token') ?? '';
  const confirmingDiscard = query.get('confirm') === '1' ? false : undefined;
  return {
    take,
    kind,
    title,
    ...(durationMs !== undefined ? { durationMs } : {}),
    ...(Number.isFinite(rawWidth) && rawWidth > 0 ? { width: rawWidth } : {}),
    ...(Number.isFinite(rawHeight) && rawHeight > 0 ? { height: rawHeight } : {}),
    ...(Number.isFinite(rawSlot) && rawSlot >= 0 ? { slot: rawSlot } : {}),
    ...(token ? { token } : {}),
    ...(confirmingDiscard !== undefined ? { confirmingDiscard } : {}),
    availableActions,
  };
}
