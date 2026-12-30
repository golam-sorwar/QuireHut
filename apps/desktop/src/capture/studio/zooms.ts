/** Pure zoom track, non-overlap, toggle and control-visibility logic for the capture studio. No DOM or native imports. */

export const ZOOM_MIN_SCALE = 1.1;
export const ZOOM_MAX_SCALE = 4.0;

export interface ZoomBlock {
  id: string;
  startMs: number;
  endMs: number;
  cx: number;
  cy: number;
  scale: number;
  auto?: boolean;
}

export interface PointerSettings {
  size: number;
  smoothness: number;
  clickEffect: boolean;
  hideWhenResting: boolean;
}

export type KeyPosition = 'bottom' | 'top' | 'bottom-left' | 'bottom-right';

export interface KeySettings {
  show: boolean;
  position: KeyPosition;
  size: number;
}

export interface ZoomTrackState {
  enabled: boolean;
  zooms: ZoomBlock[];
  savedWhenDisabled: ZoomBlock[];
}

export interface TrackPresence {
  hasPointer: boolean;
  hasKeys: boolean;
}

export interface VisibleTrackControls {
  showPointer: boolean;
  showKeys: boolean;
}

function clamp(value: number, min: number, max: number, fallback: number): number {
  if (Number.isNaN(value)) return fallback;
  if (value < min) return min;
  if (value > max) return max;
  return value;
}

function cloneZoom(block: ZoomBlock): ZoomBlock {
  const copy: ZoomBlock = {
    id: block.id,
    startMs: block.startMs,
    endMs: block.endMs,
    cx: block.cx,
    cy: block.cy,
    scale: block.scale,
  };
  if (block.auto !== undefined) {
    copy.auto = block.auto;
  }
  return copy;
}

function cloneZooms(zooms: readonly ZoomBlock[]): ZoomBlock[] {
  return zooms.map(cloneZoom);
}

function safeDurationMs(durationMs: number): number {
  return Number.isFinite(durationMs) && durationMs > 0 ? durationMs : 0;
}

function normalizeZoom(block: ZoomBlock, durationMs: number): ZoomBlock | undefined {
  if (!Number.isFinite(block.startMs) || !Number.isFinite(block.endMs)) {
    return undefined;
  }
  const startMs = clamp(block.startMs, 0, durationMs, 0);
  const endMs = clamp(block.endMs, 0, durationMs, 0);
  if (endMs <= startMs) {
    return undefined;
  }
  const normalized: ZoomBlock = {
    id: block.id,
    startMs,
    endMs,
    cx: clamp(block.cx, 0, 1, 0.5),
    cy: clamp(block.cy, 0, 1, 0.5),
    scale: clamp(block.scale, ZOOM_MIN_SCALE, ZOOM_MAX_SCALE, ZOOM_MIN_SCALE),
  };
  if (block.auto !== undefined) {
    normalized.auto = block.auto;
  }
  return normalized;
}

/**
 * Normalizes zoom blocks so they fit within `[0, durationMs]`, never overlap,
 * keep scales in `[1.1, 4.0]` and centers in `[0, 1]`, and drop empty ranges.
 */
export function enforceNoOverlap(zooms: ZoomBlock[], durationMs: number): ZoomBlock[] {
  const limit = safeDurationMs(durationMs);
  if (limit === 0 || zooms.length === 0) {
    return [];
  }

  const normalized: Array<{ block: ZoomBlock; index: number }> = [];
  for (let i = 0; i < zooms.length; i += 1) {
    const raw = zooms[i];
    if (!raw) continue;
    const item = normalizeZoom(raw, limit);
    if (item) {
      normalized.push({ block: item, index: i });
    }
  }

  normalized.sort((a, b) => {
    if (a.block.startMs !== b.block.startMs) return a.block.startMs - b.block.startMs;
    if (a.block.endMs !== b.block.endMs) return a.block.endMs - b.block.endMs;
    return a.index - b.index;
  });

  const result: ZoomBlock[] = [];
  for (const entry of normalized) {
    const prev = result[result.length - 1];
    const current = entry.block;
    if (prev && current.startMs < prev.endMs) {
      current.startMs = prev.endMs;
      if (current.endMs <= current.startMs) {
        continue;
      }
    }
    result.push(current);
  }
  return result;
}

/** Adds a zoom block (replacing any existing block with the same id) and enforces non-overlap. */
export function addZoom(state: ZoomTrackState, block: ZoomBlock, durationMs: number): ZoomTrackState {
  const withoutDuplicate = state.zooms.filter((z) => z.id !== block.id);
  return {
    enabled: state.enabled,
    zooms: enforceNoOverlap([...withoutDuplicate, block], durationMs),
    savedWhenDisabled: cloneZooms(state.savedWhenDisabled),
  };
}

/** Moves a zoom block by `deltaMs`, keeping it within the timeline and free space between neighbors. */
export function moveZoom(state: ZoomTrackState, id: string, deltaMs: number, durationMs: number): ZoomTrackState {
  const limit = safeDurationMs(durationMs);
  const base = enforceNoOverlap(state.zooms, limit);
  const idx = base.findIndex((z) => z.id === id);
  const target = idx >= 0 ? base[idx] : undefined;
  if (!target || !Number.isFinite(deltaMs) || deltaMs === 0) {
    return {
      enabled: state.enabled,
      zooms: base,
      savedWhenDisabled: cloneZooms(state.savedWhenDisabled),
    };
  }

  const prev = idx > 0 ? base[idx - 1] : undefined;
  const next = idx + 1 < base.length ? base[idx + 1] : undefined;
  const minStart = prev ? prev.endMs : 0;
  const maxEnd = next ? next.startMs : limit;
  const length = target.endMs - target.startMs;

  let startMs: number;
  let endMs: number;
  if (maxEnd - minStart >= length) {
    startMs = clamp(target.startMs + deltaMs, minStart, maxEnd - length, target.startMs);
    endMs = startMs + length;
  } else {
    startMs = minStart;
    endMs = maxEnd;
  }

  const nextZooms = base.slice();
  nextZooms[idx] = { ...target, startMs, endMs };
  return {
    enabled: state.enabled,
    zooms: enforceNoOverlap(nextZooms, limit),
    savedWhenDisabled: cloneZooms(state.savedWhenDisabled),
  };
}

/** Stretches a zoom block's start or end edge without overlapping neighboring zooms. */
export function stretchZoom(
  state: ZoomTrackState,
  id: string,
  edge: 'start' | 'end',
  nextMs: number,
  durationMs: number,
): ZoomTrackState {
  const limit = safeDurationMs(durationMs);
  const base = enforceNoOverlap(state.zooms, limit);
  const idx = base.findIndex((z) => z.id === id);
  const target = idx >= 0 ? base[idx] : undefined;
  if (!target || !Number.isFinite(nextMs)) {
    return {
      enabled: state.enabled,
      zooms: base,
      savedWhenDisabled: cloneZooms(state.savedWhenDisabled),
    };
  }

  const prev = idx > 0 ? base[idx - 1] : undefined;
  const next = idx + 1 < base.length ? base[idx + 1] : undefined;
  const minStart = prev ? prev.endMs : 0;
  const maxEnd = next ? next.startMs : limit;

  const updated: ZoomBlock =
    edge === 'start'
      ? { ...target, startMs: clamp(nextMs, minStart, target.endMs, target.startMs) }
      : { ...target, endMs: clamp(nextMs, target.startMs, maxEnd, target.endMs) };

  const nextZooms = base.slice();
  nextZooms[idx] = updated;
  return {
    enabled: state.enabled,
    zooms: enforceNoOverlap(nextZooms, limit),
    savedWhenDisabled: cloneZooms(state.savedWhenDisabled),
  };
}

/** Applies a partial update to a zoom block and enforces clamps and non-overlap. */
export function updateZoom(
  state: ZoomTrackState,
  id: string,
  patch: Partial<Omit<ZoomBlock, 'id'>>,
  durationMs: number,
): ZoomTrackState {
  const nextZooms = state.zooms.map((z) => (z.id === id ? { ...z, ...patch, id: z.id } : z));
  return {
    enabled: state.enabled,
    zooms: enforceNoOverlap(nextZooms, durationMs),
    savedWhenDisabled: cloneZooms(state.savedWhenDisabled),
  };
}

/** Removes the zoom block with the given id. */
export function removeZoom(state: ZoomTrackState, id: string): ZoomTrackState {
  return {
    enabled: state.enabled,
    zooms: cloneZooms(state.zooms.filter((z) => z.id !== id)),
    savedWhenDisabled: cloneZooms(state.savedWhenDisabled),
  };
}

/**
 * Turns all zooms off or on. Turning off saves the exact current zooms;
 * turning back on restores those exact zooms unchanged.
 */
export function setZoomsEnabled(state: ZoomTrackState, enabled: boolean): ZoomTrackState {
  if (enabled === state.enabled) {
    return {
      enabled: state.enabled,
      zooms: cloneZooms(state.zooms),
      savedWhenDisabled: cloneZooms(state.savedWhenDisabled),
    };
  }
  if (!enabled) {
    return {
      enabled: false,
      zooms: [],
      savedWhenDisabled: cloneZooms(state.zooms),
    };
  }
  return {
    enabled: true,
    zooms: cloneZooms(state.savedWhenDisabled),
    savedWhenDisabled: [],
  };
}

/** Shows pointer and key controls only when the take actually contains those tracks. */
export function visibleTrackControls(tracks: TrackPresence): VisibleTrackControls {
  return {
    showPointer: Boolean(tracks.hasPointer),
    showKeys: Boolean(tracks.hasKeys),
  };
}
