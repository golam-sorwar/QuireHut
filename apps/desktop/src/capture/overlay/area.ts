/** Pure geometry helpers for the frozen screen capture overlay. */

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Bounds {
  width: number;
  height: number;
}

export interface RealRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export type Handle = 'n' | 's' | 'e' | 'w' | 'ne' | 'nw' | 'se' | 'sw';

export const HANDLES: readonly Handle[] = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'];

export interface SelectionState {
  rect: Rect | null;
  mode: 'idle' | 'drawing' | 'moving' | 'resizing';
  handle: Handle | null;
}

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

/** Keeps a selection inside the screen bounds, normalizing negative dimensions. */
export function clampRect(rect: Rect, bounds: Bounds): Rect {
  const b = safeBounds(bounds);
  const rawX = finiteOr(rect.x);
  const rawY = finiteOr(rect.y);
  const rawW = finiteOr(rect.width);
  const rawH = finiteOr(rect.height);

  const x0 = rawW >= 0 ? rawX : rawX + rawW;
  const x1 = rawW >= 0 ? rawX + rawW : rawX;
  const y0 = rawH >= 0 ? rawY : rawY + rawH;
  const y1 = rawH >= 0 ? rawY + rawH : rawY;

  const cx0 = clamp(x0, 0, b.width);
  const cx1 = clamp(x1, 0, b.width);
  const cy0 = clamp(y0, 0, b.height);
  const cy1 = clamp(y1, 0, b.height);

  return {
    x: cx0,
    y: cy0,
    width: Math.max(0, cx1 - cx0),
    height: Math.max(0, cy1 - cy0),
  };
}

/** Builds a clamped selection rectangle from a pointer drag in any direction. */
export function rectFromDrag(startX: number, startY: number, curX: number, curY: number, bounds: Bounds): Rect {
  const b = safeBounds(bounds);
  const sx = clamp(finiteOr(startX), 0, b.width);
  const sy = clamp(finiteOr(startY), 0, b.height);
  const cx = clamp(finiteOr(curX), 0, b.width);
  const cy = clamp(finiteOr(curY), 0, b.height);

  return {
    x: Math.min(sx, cx),
    y: Math.min(sy, cy),
    width: Math.abs(cx - sx),
    height: Math.abs(cy - sy),
  };
}

/** Moves a selection by `(dx, dy)` while preserving its size inside the bounds. */
export function moveRect(rect: Rect, dx: number, dy: number, bounds: Bounds): Rect {
  const b = safeBounds(bounds);
  const base = clampRect(rect, b);
  const maxX = Math.max(0, b.width - base.width);
  const maxY = Math.max(0, b.height - base.height);
  return {
    x: clamp(base.x + finiteOr(dx), 0, maxX),
    y: clamp(base.y + finiteOr(dy), 0, maxY),
    width: base.width,
    height: base.height,
  };
}

/** Resizes a selection from one of its eight edges or corners, flipping cleanly past opposite edges. */
export function resizeRect(rect: Rect, handle: Handle, dx: number, dy: number, bounds: Bounds): Rect {
  const b = safeBounds(bounds);
  const base = clampRect(rect, b);
  let left = base.x;
  let right = base.x + base.width;
  let top = base.y;
  let bottom = base.y + base.height;

  const moveX = finiteOr(dx);
  const moveY = finiteOr(dy);

  if (handle.includes('w')) left += moveX;
  if (handle.includes('e')) right += moveX;
  if (handle.includes('n')) top += moveY;
  if (handle.includes('s')) bottom += moveY;

  return rectFromDrag(left, top, right, bottom, b);
}

/** Converts a CSS-pixel selection into virtual desktop real physical pixels. */
export function toRealPixels(rect: Rect, scale: number, originX = 0, originY = 0): RealRect {
  const factor = Number.isFinite(scale) && scale > 0 ? scale : 1;
  const ox = finiteOr(originX);
  const oy = finiteOr(originY);
  const x0 = Math.round(ox + finiteOr(rect.x) * factor);
  const y0 = Math.round(oy + finiteOr(rect.y) * factor);
  const x1 = Math.round(ox + (finiteOr(rect.x) + Math.max(0, finiteOr(rect.width))) * factor);
  const y1 = Math.round(oy + (finiteOr(rect.y) + Math.max(0, finiteOr(rect.height))) * factor);
  return {
    x: x0,
    y: y0,
    width: Math.max(0, x1 - x0),
    height: Math.max(0, y1 - y0),
  };
}

/** Formats the selection size in real physical pixels for the live badge. */
export function formatRealSize(rect: Rect, scale: number): string {
  const real = toRealPixels(rect, scale);
  return `${real.width} × ${real.height} px`;
}
