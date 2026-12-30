/** Pure geometry, storage, action visibility and confirmation helpers for the floating capture bar. No DOM or native imports. */

export interface MonitorRect {
  id: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface BarPoint {
  x: number;
  y: number;
}

export interface BarSize {
  width: number;
  height: number;
}

export type BarPhase = 'idle' | 'countdown' | 'recording' | 'paused' | 'done';

export type BarConfirm = null | 'discard' | 'restart';

export type BarAction =
  'pause' | 'resume' | 'mute' | 'unmute' | 'camera' | 'draw' | 'bookmark' | 'restart' | 'stop' | 'discard' | 'close';

export interface BarCapabilities {
  muted: boolean;
  camera: boolean;
  draw: boolean;
  bookmark: boolean;
  restart: boolean;
}

export interface BarStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

export interface BarConfirmResult {
  nextConfirm: BarConfirm;
  proceed: boolean;
}

/** Closing the floating bar only hides the controller; it never stops an active recording. */
export const barCloseEndsRecording = false;

const BAR_POSITION_KEY_PREFIX = 'quirehut.capture.bar.position.';

function isValidMonitor(monitor: MonitorRect): boolean {
  return (
    Number.isFinite(monitor.x) &&
    Number.isFinite(monitor.y) &&
    Number.isFinite(monitor.width) &&
    Number.isFinite(monitor.height) &&
    monitor.width > 0 &&
    monitor.height > 0
  );
}

function distanceToRectSq(px: number, py: number, rect: MonitorRect): number {
  const nearestX = Math.max(rect.x, Math.min(px, rect.x + rect.width));
  const nearestY = Math.max(rect.y, Math.min(py, rect.y + rect.height));
  const dx = px - nearestX;
  const dy = py - nearestY;
  return dx * dx + dy * dy;
}

function clampAxis(value: number, origin: number, extent: number, size: number, margin: number): number {
  const available = extent - size;
  if (available <= 0) return origin;
  const safeMargin = Math.min(margin, available / 2);
  const min = origin + safeMargin;
  const max = origin + available - safeMargin;
  if (value < min) return min;
  if (value > max) return max;
  return value;
}

function positionKey(monitorId: string): string {
  return `${BAR_POSITION_KEY_PREFIX}${monitorId}`;
}

/**
 * Keeps the floating bar completely visible inside the nearest monitor's bounds.
 * When a saved position points at a monitor that is no longer connected, it clamps
 * onto the nearest remaining monitor (breaking ties in favor of the first monitor).
 */
export function clampBarToMonitors(point: BarPoint, barSize: BarSize, monitors: readonly MonitorRect[], margin = 12): BarPoint {
  const safeWidth = Number.isFinite(barSize.width) && barSize.width > 0 ? barSize.width : 0;
  const safeHeight = Number.isFinite(barSize.height) && barSize.height > 0 ? barSize.height : 0;
  const safeMargin = Number.isFinite(margin) && margin >= 0 ? margin : 0;
  const validMonitors = monitors.filter(isValidMonitor);

  if (validMonitors.length === 0) {
    return {
      x: Number.isFinite(point.x) ? point.x : 0,
      y: Number.isFinite(point.y) ? point.y : 0,
    };
  }

  const first = validMonitors[0]!;
  if (!Number.isFinite(point.x) || !Number.isFinite(point.y)) {
    return {
      x: clampAxis(first.x, first.x, first.width, safeWidth, safeMargin),
      y: clampAxis(first.y, first.y, first.height, safeHeight, safeMargin),
    };
  }

  const centerX = point.x + safeWidth / 2;
  const centerY = point.y + safeHeight / 2;
  let target = first;
  let bestDist = distanceToRectSq(centerX, centerY, first);

  for (let i = 1; i < validMonitors.length; i += 1) {
    const candidate = validMonitors[i]!;
    const dist = distanceToRectSq(centerX, centerY, candidate);
    if (dist < bestDist) {
      bestDist = dist;
      target = candidate;
    }
  }

  return {
    x: clampAxis(point.x, target.x, target.width, safeWidth, safeMargin),
    y: clampAxis(point.y, target.y, target.height, safeHeight, safeMargin),
  };
}

/** Saves the bar position for a specific monitor, ignoring storage errors safely. */
export function saveBarPosition(storage: BarStorage | null | undefined, monitorId: string, point: BarPoint): boolean {
  if (!storage || !monitorId || !Number.isFinite(point.x) || !Number.isFinite(point.y)) {
    return false;
  }
  try {
    storage.setItem(positionKey(monitorId), JSON.stringify({ x: point.x, y: point.y }));
    return true;
  } catch {
    return false;
  }
}

/** Loads the saved bar position for a specific monitor, returning null if missing or unreadable. */
export function loadBarPosition(storage: BarStorage | null | undefined, monitorId: string): BarPoint | null {
  if (!storage || !monitorId) return null;
  try {
    const raw = storage.getItem(positionKey(monitorId));
    if (!raw) return null;
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== 'object' || parsed === null) return null;
    const record = parsed as Record<string, unknown>;
    if (typeof record.x !== 'number' || typeof record.y !== 'number') return null;
    if (!Number.isFinite(record.x) || !Number.isFinite(record.y)) return null;
    return { x: record.x, y: record.y };
  } catch {
    return null;
  }
}

/** Returns only the actions that make sense for the current session phase and capabilities. */
export function visibleBarActions(phase: BarPhase, capabilities: BarCapabilities): BarAction[] {
  switch (phase) {
    case 'idle':
    case 'done':
      return ['close'];
    case 'countdown':
      return ['discard', 'close'];
    case 'recording':
    case 'paused': {
      const actions: BarAction[] = [phase === 'recording' ? 'pause' : 'resume', capabilities.muted ? 'unmute' : 'mute'];
      if (capabilities.camera) actions.push('camera');
      if (capabilities.draw) actions.push('draw');
      if (capabilities.bookmark) actions.push('bookmark');
      if (capabilities.restart) actions.push('restart');
      actions.push('stop', 'discard', 'close');
      return actions;
    }
  }
}

/**
 * Requires one inline confirmation step before executing destructive bar actions.
 * Switching from one requested action to the other restarts confirmation for the new action.
 */
export function confirmBarAction(current: BarConfirm, requested: 'discard' | 'restart'): BarConfirmResult {
  if (current === requested) {
    return { nextConfirm: null, proceed: true };
  }
  return { nextConfirm: requested, proceed: false };
}
