/** Pure helpers for edge snapping, keyboard geometry, magnifier sampling and overlay controls. */
import { clampRect, moveRect, rectFromDrag, type Bounds, type Rect } from './area';

export const SNAP_DISTANCE = 8;
export const MAX_EXACT_SIZE = 100_000;
export const MAGNIFIER_GRID = 11;

export type OverlayMode = 'area' | 'screen' | 'colour';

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
}

export const OVERLAY_STORAGE_KEY = 'quirehut.capture.overlay.v1';

export const OVERLAY_MODES: readonly OverlayModeItem[] = [
  { id: 'area', label: 'Area' },
  { id: 'screen', label: 'Screen' },
  { id: 'colour', label: 'Colour' },
];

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
 * Snaps the edges of `rect` to nearby screen edges while preserving its size.
 * Pass `disabled = true` (for example while holding Alt) to bypass snapping.
 */
export function snapRect(rect: Rect, bounds: Bounds, threshold = SNAP_DISTANCE, disabled = false): SnapResult {
  const b = safeBounds(bounds);
  const base = clampRect(rect, b);
  if (disabled || !Number.isFinite(threshold) || threshold <= 0) {
    return { rect: base, snappedX: null, snappedY: null };
  }

  const snapX = nearestSnap([base.x, base.x + base.width], [0, b.width], threshold);
  const snapY = nearestSnap([base.y, base.y + base.height], [0, b.height], threshold);

  const dx = snapX ? snapX.delta : 0;
  const dy = snapY ? snapY.delta : 0;
  return {
    rect: moveRect(base, dx, dy, b),
    snappedX: snapX ? snapX.target : null,
    snappedY: snapY ? snapY.target : null,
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

export function isOverlayMode(value: unknown): value is OverlayMode {
  return OVERLAY_MODES.some((item) => item.id === value);
}

function defaultStorage(): StorageLike | null {
  try {
    return typeof globalThis.localStorage !== 'undefined' ? globalThis.localStorage : null;
  } catch {
    return null;
  }
}

/** Persists the last overlay mode and area safely. */
export function rememberOverlayState(state: OverlayMemoryState, storage?: StorageLike | null): boolean {
  const target = storage === undefined ? defaultStorage() : storage;
  if (!target) return false;
  const payload: OverlayMemoryState = {
    mode: isOverlayMode(state.mode) ? state.mode : 'area',
    area: isValidRect(state.area)
      ? { x: state.area.x, y: state.area.y, width: state.area.width, height: state.area.height }
      : null,
  };
  try {
    target.setItem(OVERLAY_STORAGE_KEY, JSON.stringify(payload));
    return true;
  } catch {
    return false;
  }
}

/** Restores the last overlay mode and area, falling back to safe defaults. */
export function loadOverlayState(storage?: StorageLike | null): OverlayMemoryState {
  const fallback: OverlayMemoryState = { mode: 'area', area: null };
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
    };
  } catch {
    return fallback;
  }
}
