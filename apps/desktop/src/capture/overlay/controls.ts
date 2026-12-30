/** Pure helpers for window snapping, keyboard geometry, magnifier sampling and overlay controls. */
import { clampRect, moveRect, rectFromDrag, type Bounds, type Rect } from './area';

export interface WindowRect {
  id: string;
  title?: string;
  rect: Rect;
}

export const SNAP_DISTANCE = 8;
export const MAX_EXACT_SIZE = 100_000;
export const MAGNIFIER_GRID = 11;

export type OverlayMode = 'area' | 'window' | 'screen' | 'scrolling' | 'text' | 'colour' | 'guide' | 'record';

export const OVERLAY_DELAYS = [0, 3, 5, 10] as const;
export type OverlayDelay = (typeof OVERLAY_DELAYS)[number];

export interface OverlayModeItem {
  id: OverlayMode;
  label: string;
}

export interface SnapResult {
  rect: Rect;
  snappedX: number | null;
  snappedY: number | null;
}

export interface MagnifierSample {
  cells: string[];
  centerHex: string;
  x: number;
  y: number;
}

export interface StorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

export interface OverlayMemoryState {
  mode: OverlayMode;
  area: Rect | null;
  delay: OverlayDelay;
}

export const OVERLAY_STORAGE_KEY = 'quirehut.capture.overlay.v1';

const ALL_MODES: readonly OverlayModeItem[] = [
  { id: 'area', label: 'Area' },
  { id: 'window', label: 'Window' },
  { id: 'screen', label: 'Screen' },
  { id: 'scrolling', label: 'Scrolling' },
  { id: 'text', label: 'Text' },
  { id: 'colour', label: 'Colour' },
  { id: 'guide', label: 'Guide' },
  { id: 'record', label: 'Record' },
];

const MODE_SET: ReadonlySet<string> = new Set(ALL_MODES.map((m) => m.id));
const DELAY_SET: ReadonlySet<number> = new Set(OVERLAY_DELAYS);

function finiteOr(value: number, fallback = 0): number {
  return Number.isFinite(value) ? value : fallback;
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

function safeBounds(bounds: Bounds): Bounds {
  return {
    width: Math.max(0, finiteOr(bounds.width)),
    height: Math.max(0, finiteOr(bounds.height)),
  };
}

function isValidRect(rect: unknown): rect is Rect {
  if (!rect || typeof rect !== 'object') return false;
  const r = rect as Record<string, unknown>;
  return (
    typeof r.x === 'number' &&
    typeof r.y === 'number' &&
    typeof r.width === 'number' &&
    typeof r.height === 'number' &&
    Number.isFinite(r.x) &&
    Number.isFinite(r.y) &&
    Number.isFinite(r.width) &&
    Number.isFinite(r.height) &&
    r.width > 0 &&
    r.height > 0
  );
}

function edgeTargets(windows: readonly WindowRect[], bounds?: Bounds): { xs: number[]; ys: number[] } {
  const xs: number[] = [];
  const ys: number[] = [];
  if (bounds) {
    const b = safeBounds(bounds);
    xs.push(0, b.width);
    ys.push(0, b.height);
  }
  for (const w of windows) {
    const r = w.rect;
    if (!isValidRect(r)) continue;
    xs.push(r.x, r.x + r.width);
    ys.push(r.y, r.y + r.height);
  }
  return { xs, ys };
}

function nearestSnap(
  candidates: readonly number[],
  targets: readonly number[],
  threshold: number,
): { delta: number; target: number } | null {
  let bestDist = threshold + Number.EPSILON;
  let best: { delta: number; target: number } | null = null;
  for (const value of candidates) {
    for (const target of targets) {
      const dist = Math.abs(target - value);
      if (dist <= threshold && dist < bestDist) {
        bestDist = dist;
        best = { delta: target - value, target };
      }
    }
  }
  return best;
}

/**
 * Finds the topmost window containing `(x, y)`.
 * Windows are expected in painter's order (bottom-to-top), so the last matching window wins.
 */
export function hitWindow(windows: readonly WindowRect[], x: number, y: number): WindowRect | null {
  if (!Number.isFinite(x) || !Number.isFinite(y)) return null;
  for (let i = windows.length - 1; i >= 0; i -= 1) {
    const w = windows[i];
    if (!w) continue;
    const r = w.rect;
    if (!isValidRect(r)) continue;
    if (x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height) {
      return w;
    }
  }
  return null;
}

/**
 * Snaps the edges of `rect` to nearby window and screen edges while preserving its size.
 * Pass `disabled = true` (for example while holding Alt) to bypass snapping.
 */
export function snapRect(
  rect: Rect,
  windows: readonly WindowRect[],
  bounds: Bounds,
  threshold = SNAP_DISTANCE,
  disabled = false,
): SnapResult {
  const b = safeBounds(bounds);
  const base = clampRect(rect, b);
  if (disabled || !Number.isFinite(threshold) || threshold <= 0) {
    return { rect: base, snappedX: null, snappedY: null };
  }

  const { xs, ys } = edgeTargets(windows, b);
  const snapX = nearestSnap([base.x, base.x + base.width], xs, threshold);
  const snapY = nearestSnap([base.y, base.y + base.height], ys, threshold);

  const dx = snapX ? snapX.delta : 0;
  const dy = snapY ? snapY.delta : 0;
  return {
    rect: moveRect(base, dx, dy, b),
    snappedX: snapX ? snapX.target : null,
    snappedY: snapY ? snapY.target : null,
  };
}

/**
 * Snaps a point to nearby window edges.
 * Pass `disabled = true` (for example while holding Alt) to bypass snapping.
 */
export function snapPoint(
  x: number,
  y: number,
  windows: readonly WindowRect[],
  threshold = SNAP_DISTANCE,
  disabled = false,
): { x: number; y: number } {
  const sx = finiteOr(x);
  const sy = finiteOr(y);
  if (disabled || !Number.isFinite(threshold) || threshold <= 0) {
    return { x: sx, y: sy };
  }
  const { xs, ys } = edgeTargets(windows);
  const snapX = nearestSnap([sx], xs, threshold);
  const snapY = nearestSnap([sy], ys, threshold);
  return {
    x: snapX ? snapX.target : sx,
    y: snapY ? snapY.target : sy,
  };
}

/** Builds a clamped square selection anchored at `(startX, startY)` while holding Shift. */
export function constrainSquare(startX: number, startY: number, curX: number, curY: number, bounds: Bounds): Rect {
  const b = safeBounds(bounds);
  const sx = clamp(finiteOr(startX), 0, b.width);
  const sy = clamp(finiteOr(startY), 0, b.height);
  const cx = clamp(finiteOr(curX), 0, b.width);
  const cy = clamp(finiteOr(curY), 0, b.height);

  const dx = cx - sx;
  const dy = cy - sy;
  const signX = dx < 0 ? -1 : 1;
  const signY = dy < 0 ? -1 : 1;
  const maxX = signX > 0 ? b.width - sx : sx;
  const maxY = signY > 0 ? b.height - sy : sy;
  const side = Math.min(Math.max(Math.abs(dx), Math.abs(dy)), maxX, maxY);

  return rectFromDrag(sx, sy, sx + signX * side, sy + signY * side, b);
}

/** Nudges a selection by 1 px on Arrow keys, or 10 px when Shift is held. */
export function nudgeRect(rect: Rect, key: string, shiftKey: boolean, bounds: Bounds): Rect | null {
  const step = shiftKey ? 10 : 1;
  let dx = 0;
  let dy = 0;
  if (key === 'ArrowLeft') dx = -step;
  else if (key === 'ArrowRight') dx = step;
  else if (key === 'ArrowUp') dy = -step;
  else if (key === 'ArrowDown') dy = step;
  else return null;
  return moveRect(rect, dx, dy, bounds);
}

/** Parses exact dimensions such as `"800x600"`, `"800×600"`, `"800 x 600"` or `"800, 600"`. */
export function parseExactSize(text: string): { width: number; height: number } | null {
  if (typeof text !== 'string') return null;
  const match = /^\s*(\d+(?:\.\d+)?)\s*[xX×,]\s*(\d+(?:\.\d+)?)\s*$/.exec(text);
  if (!match) return null;
  const width = Number(match[1]);
  const height = Number(match[2]);
  if (
    !Number.isFinite(width) ||
    !Number.isFinite(height) ||
    width <= 0 ||
    height <= 0 ||
    width > MAX_EXACT_SIZE ||
    height > MAX_EXACT_SIZE
  ) {
    return null;
  }
  return { width, height };
}

/** Applies an exact width and height to `rect` while keeping it inside `bounds`. */
export function applyExactSize(rect: Rect, width: number, height: number, bounds: Bounds): Rect {
  const b = safeBounds(bounds);
  const base = clampRect(rect, b);
  const safeW = Number.isFinite(width) && width > 0 ? Math.min(width, b.width) : base.width;
  const safeH = Number.isFinite(height) && height > 0 ? Math.min(height, b.height) : base.height;
  const x = clamp(base.x, 0, Math.max(0, b.width - safeW));
  const y = clamp(base.y, 0, Math.max(0, b.height - safeH));
  return { x, y, width: safeW, height: safeH };
}

function byteHex(value: number): string {
  const clamped = clamp(Math.round(finiteOr(value)), 0, 255);
  return clamped.toString(16).toUpperCase().padStart(2, '0');
}

/** Formats RGB channel values as uppercase `#RRGGBB`. */
export function pixelHex(r: number, g: number, b: number): string {
  return `#${byteHex(r)}${byteHex(g)}${byteHex(b)}`;
}

/** Samples an odd square grid of RGBA pixels around `(cx, cy)`, clamping at image edges. */
export function sampleGrid(
  pixels: ArrayLike<number>,
  width: number,
  height: number,
  cx: number,
  cy: number,
  grid = MAGNIFIER_GRID,
): MagnifierSample {
  const rawGrid = Number.isFinite(grid) && grid > 0 ? Math.floor(grid) : MAGNIFIER_GRID;
  const size = rawGrid % 2 === 0 ? rawGrid + 1 : rawGrid;
  const safeW = Number.isFinite(width) ? Math.floor(width) : 0;
  const safeH = Number.isFinite(height) ? Math.floor(height) : 0;

  if (safeW <= 0 || safeH <= 0 || pixels.length < safeW * safeH * 4) {
    return {
      cells: Array.from({ length: size * size }, () => '#000000'),
      centerHex: '#000000',
      x: 0,
      y: 0,
    };
  }

  const x = clamp(Math.round(finiteOr(cx)), 0, safeW - 1);
  const y = clamp(Math.round(finiteOr(cy)), 0, safeH - 1);
  const half = Math.floor(size / 2);
  const cells: string[] = [];

  for (let dy = -half; dy <= half; dy += 1) {
    const sy = clamp(y + dy, 0, safeH - 1);
    for (let dx = -half; dx <= half; dx += 1) {
      const sx = clamp(x + dx, 0, safeW - 1);
      const offset = (sy * safeW + sx) * 4;
      cells.push(pixelHex(pixels[offset] ?? 0, pixels[offset + 1] ?? 0, pixels[offset + 2] ?? 0));
    }
  }

  const centerHex = cells[half * size + half] ?? '#000000';
  return { cells, centerHex, x, y };
}

/** Returns the mode bar items, hiding `Window` when no windows are available. */
export function visibleModes(hasWindows: boolean): OverlayModeItem[] {
  return hasWindows ? [...ALL_MODES] : ALL_MODES.filter((item) => item.id !== 'window');
}

export function isOverlayMode(value: unknown): value is OverlayMode {
  return typeof value === 'string' && MODE_SET.has(value);
}

export function isOverlayDelay(value: unknown): value is OverlayDelay {
  return typeof value === 'number' && DELAY_SET.has(value);
}

function defaultStorage(): StorageLike | null {
  try {
    return typeof globalThis.localStorage !== 'undefined' ? globalThis.localStorage : null;
  } catch {
    return null;
  }
}

/** Persists the last overlay mode, area and delay safely. */
export function rememberOverlayState(state: OverlayMemoryState, storage?: StorageLike | null): boolean {
  const target = storage === undefined ? defaultStorage() : storage;
  if (!target) return false;
  const payload: OverlayMemoryState = {
    mode: isOverlayMode(state.mode) ? state.mode : 'area',
    area: isValidRect(state.area)
      ? { x: state.area.x, y: state.area.y, width: state.area.width, height: state.area.height }
      : null,
    delay: isOverlayDelay(state.delay) ? state.delay : 0,
  };
  try {
    target.setItem(OVERLAY_STORAGE_KEY, JSON.stringify(payload));
    return true;
  } catch {
    return false;
  }
}

/** Restores the last overlay mode, area and delay, falling back to safe defaults. */
export function loadOverlayState(storage?: StorageLike | null): OverlayMemoryState {
  const fallback: OverlayMemoryState = { mode: 'area', area: null, delay: 0 };
  const target = storage === undefined ? defaultStorage() : storage;
  if (!target) return fallback;
  try {
    const raw = target.getItem(OVERLAY_STORAGE_KEY);
    if (!raw) return fallback;
    const parsed = JSON.parse(raw) as Record<string, unknown>;
    if (!parsed || typeof parsed !== 'object') return fallback;
    return {
      mode: isOverlayMode(parsed.mode) ? parsed.mode : 'area',
      area: isValidRect(parsed.area)
        ? { x: parsed.area.x, y: parsed.area.y, width: parsed.area.width, height: parsed.area.height }
        : null,
      delay: isOverlayDelay(parsed.delay) ? parsed.delay : 0,
    };
  } catch {
    return fallback;
  }
}

/** True when "Same area again" should be skipped because no reusable area fits the mode. */
export function shouldSkipForSameArea(mode: OverlayMode, lastArea: Rect | null): boolean {
  if (!isValidRect(lastArea)) return true;
  return mode === 'screen' || mode === 'window';
}
