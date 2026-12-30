/** Pure helpers for free-shape masking, multi-area bounds, content trimming and repeat capture guards. */

export interface Point {
  x: number;
  y: number;
}

export interface Area {
  x: number;
  y: number;
  w: number;
  h: number;
}

export const MIN_REPEAT_SECONDS = 2;
export const MAX_REPEAT_SECONDS = 60;
export const MAX_REPEAT_COUNT = 500;
export const MIN_FREE_BYTES = 128 * 1024 * 1024;

export type RepeatStopReason = 'limit' | 'space' | 'closing';

export interface RepeatState {
  intervalSeconds: number;
  count: number;
  active: boolean;
  stopReason: RepeatStopReason | null;
}

export interface RepeatStepResult {
  state: RepeatState;
  take: boolean;
  stopReason: RepeatStopReason | null;
}

function validDimension(value: number): number {
  return Number.isFinite(value) && value > 0 ? Math.floor(value) : 0;
}

/** Tests whether `(x, y)` lies inside `polygon` using even-odd ray casting. */
export function pointInPolygon(x: number, y: number, polygon: readonly Point[]): boolean {
  if (!Number.isFinite(x) || !Number.isFinite(y) || polygon.length < 3) return false;
  let inside = false;
  for (let i = 0, j = polygon.length - 1; i < polygon.length; j = i, i += 1) {
    const pi = polygon[i];
    const pj = polygon[j];
    if (!pi || !pj) continue;
    if (!Number.isFinite(pi.x) || !Number.isFinite(pi.y) || !Number.isFinite(pj.x) || !Number.isFinite(pj.y)) {
      continue;
    }
    const intersects = pi.y > y !== pj.y > y && x < ((pj.x - pi.x) * (y - pi.y)) / (pj.y - pi.y) + pi.x;
    if (intersects) inside = !inside;
  }
  return inside;
}

/** Returns a new RGBA buffer with pixels outside `polygon` cleared to transparent `[0, 0, 0, 0]`. */
export function applyFreeShapeMask(
  rgba: Uint8Array | Uint8ClampedArray,
  width: number,
  height: number,
  polygon: readonly Point[],
): Uint8ClampedArray {
  const safeW = validDimension(width);
  const safeH = validDimension(height);
  const expected = safeW * safeH * 4;
  if (safeW === 0 || safeH === 0 || rgba.length < expected) {
    return new Uint8ClampedArray(0);
  }
  if (polygon.length < 3) {
    return new Uint8ClampedArray(expected);
  }

  let minX = Number.POSITIVE_INFINITY;
  let minY = Number.POSITIVE_INFINITY;
  let maxX = Number.NEGATIVE_INFINITY;
  let maxY = Number.NEGATIVE_INFINITY;
  let validPoints = 0;

  for (const pt of polygon) {
    if (!Number.isFinite(pt.x) || !Number.isFinite(pt.y)) continue;
    validPoints += 1;
    if (pt.x < minX) minX = pt.x;
    if (pt.x > maxX) maxX = pt.x;
    if (pt.y < minY) minY = pt.y;
    if (pt.y > maxY) maxY = pt.y;
  }

  if (validPoints < 3) {
    return new Uint8ClampedArray(expected);
  }

  // Copy into a fresh buffer so the caller's pixels are never mutated.
  const out = new Uint8ClampedArray(rgba.subarray(0, expected));
  for (let y = 0; y < safeH; y += 1) {
    const py = y + 0.5;
    const rowOutside = py < minY || py > maxY;
    for (let x = 0; x < safeW; x += 1) {
      const px = x + 0.5;
      if (rowOutside || px < minX || px > maxX || !pointInPolygon(px, py, polygon)) {
        const offset = (y * safeW + x) * 4;
        out[offset] = 0;
        out[offset + 1] = 0;
        out[offset + 2] = 0;
        out[offset + 3] = 0;
      }
    }
  }
  return out;
}

/** Returns the tight bounding box enclosing all valid positive-sized areas, or `null` if none exist. */
export function combineAreas(areas: readonly Area[]): Area | null {
  let minX = Number.POSITIVE_INFINITY;
  let minY = Number.POSITIVE_INFINITY;
  let maxX = Number.NEGATIVE_INFINITY;
  let maxY = Number.NEGATIVE_INFINITY;
  let found = false;

  for (const area of areas) {
    if (
      !Number.isFinite(area.x) ||
      !Number.isFinite(area.y) ||
      !Number.isFinite(area.w) ||
      !Number.isFinite(area.h) ||
      area.w <= 0 ||
      area.h <= 0
    ) {
      continue;
    }
    found = true;
    if (area.x < minX) minX = area.x;
    if (area.y < minY) minY = area.y;
    if (area.x + area.w > maxX) maxX = area.x + area.w;
    if (area.y + area.h > maxY) maxY = area.y + area.h;
  }

  if (!found) return null;
  return { x: minX, y: minY, w: maxX - minX, h: maxY - minY };
}

/**
 * Finds the tight rectangle around pixels that differ from the top-left corner background colour
 * and are not fully transparent. Returns `null` when the image is empty, fully transparent, or uniform.
 */
export function fitToContent(rgba: Uint8Array | Uint8ClampedArray, width: number, height: number, tolerance = 2): Area | null {
  const safeW = validDimension(width);
  const safeH = validDimension(height);
  const expected = safeW * safeH * 4;
  if (safeW === 0 || safeH === 0 || rgba.length < expected) {
    return null;
  }

  const tol = Number.isFinite(tolerance) && tolerance >= 0 ? tolerance : 2;
  const bgR = rgba[0] ?? 0;
  const bgG = rgba[1] ?? 0;
  const bgB = rgba[2] ?? 0;
  const bgA = rgba[3] ?? 0;

  let minX = safeW;
  let minY = safeH;
  let maxX = -1;
  let maxY = -1;

  for (let y = 0; y < safeH; y += 1) {
    for (let x = 0; x < safeW; x += 1) {
      const offset = (y * safeW + x) * 4;
      const a = rgba[offset + 3] ?? 0;
      if (a === 0) continue;

      if (bgA > 0) {
        const r = rgba[offset] ?? 0;
        const g = rgba[offset + 1] ?? 0;
        const b = rgba[offset + 2] ?? 0;
        if (Math.abs(r - bgR) <= tol && Math.abs(g - bgG) <= tol && Math.abs(b - bgB) <= tol && Math.abs(a - bgA) <= tol) {
          continue;
        }
      }

      if (x < minX) minX = x;
      if (x > maxX) maxX = x;
      if (y < minY) minY = y;
      if (y > maxY) maxY = y;
    }
  }

  if (maxX < minX || maxY < minY) return null;
  return { x: minX, y: minY, w: maxX - minX + 1, h: maxY - minY + 1 };
}

/** Clamps a repeat capture interval to the supported range `[2, 60]` seconds. */
export function clampRepeatSeconds(s: number): number {
  if (!Number.isFinite(s)) return MIN_REPEAT_SECONDS;
  return Math.min(MAX_REPEAT_SECONDS, Math.max(MIN_REPEAT_SECONDS, s));
}

/** Creates an active repeat capture guard state with a clamped interval. */
export function createRepeatState(intervalSeconds: number): RepeatState {
  return {
    intervalSeconds: clampRepeatSeconds(intervalSeconds),
    count: 0,
    active: true,
    stopReason: null,
  };
}

/**
 * Evaluates the next repeat capture tick. Stops automatically when closing,
 * when free disk space drops below `MIN_FREE_BYTES`, or upon reaching `MAX_REPEAT_COUNT`.
 */
export function stepRepeat(state: RepeatState, freeBytes: number, closing = false): RepeatStepResult {
  if (!state.active) {
    return { state, take: false, stopReason: state.stopReason };
  }
  if (closing) {
    const next: RepeatState = { ...state, active: false, stopReason: 'closing' };
    return { state: next, take: false, stopReason: 'closing' };
  }
  if (!Number.isFinite(freeBytes) || freeBytes < MIN_FREE_BYTES) {
    const next: RepeatState = { ...state, active: false, stopReason: 'space' };
    return { state: next, take: false, stopReason: 'space' };
  }
  if (state.count >= MAX_REPEAT_COUNT) {
    const next: RepeatState = { ...state, active: false, stopReason: 'limit' };
    return { state: next, take: false, stopReason: 'limit' };
  }

  const count = state.count + 1;
  if (count >= MAX_REPEAT_COUNT) {
    const next: RepeatState = { ...state, count, active: false, stopReason: 'limit' };
    return { state: next, take: true, stopReason: 'limit' };
  }

  const next: RepeatState = { ...state, count };
  return { state: next, take: true, stopReason: null };
}

/** Manually stops an active repeat capture session without discarding its count. */
export function stopRepeat(state: RepeatState): RepeatState {
  return { ...state, active: false };
}
