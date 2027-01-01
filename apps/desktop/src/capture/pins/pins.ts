/** Pure state and geometry helpers for pinned picture windows. No DOM or native imports. */

export const MAX_PINS = 20;
export const MIN_SIDE = 48;
export const MAX_SIDE = 8192;
export const MIN_OPACITY = 0.2;
export const MAX_OPACITY = 1;
export const OPACITY_STEP = 0.05;

export interface PinStateSnapshot {
  token: string;
  take: string;
  x: number;
  y: number;
  width: number;
  height: number;
  aspect: number;
  opacity: number;
  clickThrough: boolean;
  label: string;
}

export interface PinSize {
  width: number;
  height: number;
}

export interface PinMove {
  dx: number;
  dy: number;
}

export interface AllowClicksMenuState {
  enabled: boolean;
  label: string;
}

/** Clamps opacity to the safe visible range (`0.2..=1`). Non-finite inputs return `1`. */
export function clampOpacity(value: number): number {
  if (!Number.isFinite(value)) return MAX_OPACITY;
  return Math.min(MAX_OPACITY, Math.max(MIN_OPACITY, value));
}

/** Adjusts opacity from `+`/`=` or `-`/`_` keyboard shortcuts. */
export function stepOpacity(current: number, key: string): number | null {
  if (key === '+' || key === '=') {
    return clampOpacity(Math.round((clampOpacity(current) + OPACITY_STEP) * 100) / 100);
  }
  if (key === '-' || key === '_') {
    return clampOpacity(Math.round((clampOpacity(current) - OPACITY_STEP) * 100) / 100);
  }
  return null;
}

/** Computes a bounded window size from `nextWidth` while strictly preserving aspect ratio. */
export function resizeKeepingAspect(width: number, height: number, aspect: number, nextWidth: number): PinSize {
  const fallbackAspect = height > 0 && Number.isFinite(width / height) && width / height > 0 ? width / height : 1;
  const safeAspect = Number.isFinite(aspect) && aspect > 0 ? aspect : fallbackAspect;
  let w = Math.min(MAX_SIDE, Math.max(MIN_SIDE, Number.isFinite(nextWidth) ? nextWidth : width));
  let h = Math.round(w / safeAspect);
  if (h < MIN_SIDE) {
    h = MIN_SIDE;
    w = Math.min(MAX_SIDE, Math.max(MIN_SIDE, Math.round(h * safeAspect)));
  } else if (h > MAX_SIDE) {
    h = MAX_SIDE;
    w = Math.min(MAX_SIDE, Math.max(MIN_SIDE, Math.round(h * safeAspect)));
  }
  return {
    width: Math.min(MAX_SIDE, Math.max(MIN_SIDE, Math.round(w))),
    height: Math.min(MAX_SIDE, Math.max(MIN_SIDE, Math.round(h))),
  };
}

/** Maps arrow keys to a 1 px nudge, or 10 px while Shift is held. */
export function arrowMove(key: string, shiftKey: boolean): PinMove | null {
  const step = shiftKey ? 10 : 1;
  switch (key) {
    case 'ArrowLeft':
      return { dx: -step, dy: 0 };
    case 'ArrowRight':
      return { dx: step, dy: 0 };
    case 'ArrowUp':
      return { dx: 0, dy: -step };
    case 'ArrowDown':
      return { dx: 0, dy: step };
    default:
      return null;
  }
}

/** Reports whether another picture can be pinned without exceeding `MAX_PINS`. */
export function canAddPin(count: number): boolean {
  return Number.isFinite(count) && count >= 0 && count < MAX_PINS;
}

/** Reports whether at least one open pin currently lets pointer clicks pass through. */
export function anyClickThrough(pins: readonly Pick<PinStateSnapshot, 'clickThrough'>[]): boolean {
  return pins.some((pin) => pin.clickThrough);
}

/** Describes the menu and tray recovery item that restores clicks on all pinned pictures. */
export function allowClicksMenuState(pins: readonly Pick<PinStateSnapshot, 'clickThrough'>[]): AllowClicksMenuState {
  return {
    enabled: anyClickThrough(pins),
    label: 'Pinned pictures: allow clicks',
  };
}
