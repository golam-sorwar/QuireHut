/** Pure timeline math for non-destructive cuts, trims, speed, silence candidates, bookmarks and shortcuts. */

export type TimeRange = { startMs: number; endMs: number };

export type TimelineState = {
  durationMs: number;
  trimStartMs: number;
  trimEndMs: number;
  cuts: TimeRange[];
  speed: number;
  bookmarks: number[];
  playheadMs: number;
  markInMs: number | null;
  markOutMs: number | null;
  zoom: number;
};

export type KeptSegment = {
  srcStartMs: number;
  srcEndMs: number;
  outStartMs: number;
  outEndMs: number;
};

export type TimelineKeyAction = 'toggle-play' | 'shuttle-back' | 'pause' | 'shuttle-forward';

export type TimelineKeyResult = {
  state: TimelineState;
  action?: TimelineKeyAction;
};

export const MIN_SPEED = 0.25;
export const MAX_SPEED = 4.0;
const DEFAULT_SPEED = 1.0;
const DEFAULT_FPS = 30;

function safeDuration(durationMs: number): number {
  return Number.isFinite(durationMs) && durationMs > 0 ? durationMs : 0;
}

function clampTime(ms: number, durationMs: number): number {
  const dur = safeDuration(durationMs);
  if (!Number.isFinite(ms)) return 0;
  if (ms <= 0) return 0;
  if (ms >= dur) return dur;
  return ms;
}

function clampSpeed(speed: number): number {
  if (!Number.isFinite(speed)) return DEFAULT_SPEED;
  if (speed < MIN_SPEED) return MIN_SPEED;
  if (speed > MAX_SPEED) return MAX_SPEED;
  return speed;
}

function normaliseTrim(state: Pick<TimelineState, 'durationMs' | 'trimStartMs' | 'trimEndMs'>): {
  trimStartMs: number;
  trimEndMs: number;
} {
  const dur = safeDuration(state.durationMs);
  const trimStartMs = clampTime(state.trimStartMs, dur);
  const trimEndMs = clampTime(state.trimEndMs, dur);
  return {
    trimStartMs,
    trimEndMs: trimEndMs < trimStartMs ? trimStartMs : trimEndMs,
  };
}

function compareRanges(a: TimeRange, b: TimeRange): number {
  return a.startMs - b.startMs || a.endMs - b.endMs;
}

function isInsideAnyCut(ms: number, cuts: readonly TimeRange[]): boolean {
  return cuts.some((cut) => cut.startMs <= ms && ms <= cut.endMs);
}

function collectSplitMarkers(
  cuts: readonly TimeRange[],
  trimStartMs: number,
  trimEndMs: number,
  realCuts: readonly TimeRange[],
): number[] {
  const seen = new Set<number>();
  for (const cut of cuts) {
    if (cut.startMs !== cut.endMs) continue;
    const ms = cut.startMs;
    if (!Number.isFinite(ms)) continue;
    if (ms <= trimStartMs || ms >= trimEndMs) continue;
    if (isInsideAnyCut(ms, realCuts)) continue;
    seen.add(ms);
  }
  return Array.from(seen).sort((a, b) => a - b);
}

/** Sorts, clamps to `[0, durationMs]`, drops empty or invalid ranges, and merges overlapping or touching cuts. */
export function normaliseCuts(cuts: readonly TimeRange[], durationMs: number): TimeRange[] {
  const dur = safeDuration(durationMs);
  if (dur <= 0 || cuts.length === 0) return [];

  const valid: TimeRange[] = [];
  for (const cut of cuts) {
    if (!Number.isFinite(cut.startMs) || !Number.isFinite(cut.endMs)) continue;
    const startMs = clampTime(cut.startMs, dur);
    const endMs = clampTime(cut.endMs, dur);
    if (endMs <= startMs) continue;
    valid.push({ startMs, endMs });
  }

  if (valid.length === 0) return [];
  valid.sort(compareRanges);

  const first = valid[0];
  if (!first) return [];
  const merged: TimeRange[] = [{ startMs: first.startMs, endMs: first.endMs }];
  for (let i = 1; i < valid.length; i += 1) {
    const next = valid[i];
    const last = merged[merged.length - 1];
    if (!next || !last) continue;
    if (next.startMs <= last.endMs) {
      if (next.endMs > last.endMs) last.endMs = next.endMs;
    } else {
      merged.push({ startMs: next.startMs, endMs: next.endMs });
    }
  }
  return merged;
}

/** Lists surviving source spans and their mapped output spans after trim, merged cuts, and clamped speed. */
export function keptSegments(state: TimelineState): KeptSegment[] {
  const { trimStartMs, trimEndMs } = normaliseTrim(state);
  if (trimEndMs <= trimStartMs) return [];

  const speed = clampSpeed(state.speed);
  const cuts = normaliseCuts(state.cuts, state.durationMs);
  const segments: KeptSegment[] = [];

  let srcCursor = trimStartMs;
  let outCursor = 0;

  for (const cut of cuts) {
    if (cut.endMs <= srcCursor) continue;
    if (cut.startMs >= trimEndMs) break;

    if (cut.startMs > srcCursor) {
      const srcEndMs = Math.min(cut.startMs, trimEndMs);
      const outSpan = (srcEndMs - srcCursor) / speed;
      segments.push({
        srcStartMs: srcCursor,
        srcEndMs,
        outStartMs: outCursor,
        outEndMs: outCursor + outSpan,
      });
      outCursor += outSpan;
    }
    if (cut.endMs > srcCursor) srcCursor = cut.endMs;
  }

  if (srcCursor < trimEndMs) {
    const outSpan = (trimEndMs - srcCursor) / speed;
    segments.push({
      srcStartMs: srcCursor,
      srcEndMs: trimEndMs,
      outStartMs: outCursor,
      outEndMs: outCursor + outSpan,
    });
  }

  return segments;
}

/** Total output duration in milliseconds after trim, merged cuts, and speed clamped to `[0.25, 4.0]`. */
export function outputDurationMs(state: TimelineState): number {
  const segments = keptSegments(state);
  if (segments.length === 0) return 0;

  let keptSrcMs = 0;
  for (const seg of segments) {
    keptSrcMs += seg.srcEndMs - seg.srcStartMs;
  }
  return keptSrcMs / clampSpeed(state.speed);
}

/**
 * Maps a source timestamp to its output timestamp, or `null` when trimmed or cut.
 * Non-final kept segments are half-open `[srcStartMs, srcEndMs)` so every kept source time round-trips cleanly.
 */
export function sourceToOutputMs(state: TimelineState, srcMs: number): number | null {
  if (!Number.isFinite(srcMs)) return null;

  const segments = keptSegments(state);
  if (segments.length === 0) return null;

  const speed = clampSpeed(state.speed);
  for (let i = 0; i < segments.length; i += 1) {
    const seg = segments[i];
    if (!seg) continue;
    const isLast = i === segments.length - 1;
    const inSegment = isLast ? srcMs >= seg.srcStartMs && srcMs <= seg.srcEndMs : srcMs >= seg.srcStartMs && srcMs < seg.srcEndMs;
    if (inSegment) {
      return seg.outStartMs + (srcMs - seg.srcStartMs) / speed;
    }
  }
  return null;
}

/** Maps an output timestamp back to the corresponding kept source timestamp, clamped to the output bounds. */
export function outputToSourceMs(state: TimelineState, outMs: number): number {
  const segments = keptSegments(state);
  if (segments.length === 0) return normaliseTrim(state).trimStartMs;

  const first = segments[0];
  const last = segments[segments.length - 1];
  if (!first || !last) return normaliseTrim(state).trimStartMs;
  if (!Number.isFinite(outMs) || outMs <= 0) return first.srcStartMs;
  if (outMs >= last.outEndMs) return last.srcEndMs;

  const speed = clampSpeed(state.speed);
  for (let i = 0; i < segments.length; i += 1) {
    const seg = segments[i];
    if (!seg) continue;
    if (i === segments.length - 1 || outMs < seg.outEndMs) {
      return seg.srcStartMs + (outMs - seg.outStartMs) * speed;
    }
  }
  return last.srcEndMs;
}

/**
 * Returns a new `cuts` list with a zero-length boundary recorded at `atMs` when it sits strictly inside
 * the trimmed timeline and outside existing cuts. Output duration and time mapping remain unchanged.
 */
export function splitAt(state: TimelineState, atMs: number): TimeRange[] {
  const dur = safeDuration(state.durationMs);
  const { trimStartMs, trimEndMs } = normaliseTrim(state);
  const realCuts = normaliseCuts(state.cuts, dur);
  const markers = collectSplitMarkers(state.cuts, trimStartMs, trimEndMs, realCuts);

  if (Number.isFinite(atMs) && atMs > trimStartMs && atMs < trimEndMs && !isInsideAnyCut(atMs, realCuts)) {
    if (!markers.includes(atMs)) markers.push(atMs);
  }

  return [...realCuts, ...markers.map((ms) => ({ startMs: ms, endMs: ms }))].sort(compareRanges);
}

/** Returns a new state with `[startMs, endMs]` removed from the timeline; reversed bounds are swapped safely. */
export function cutRange(state: TimelineState, startMs: number, endMs: number): TimelineState {
  if (!Number.isFinite(startMs) || !Number.isFinite(endMs)) return { ...state };

  const dur = safeDuration(state.durationMs);
  const lo = clampTime(Math.min(startMs, endMs), dur);
  const hi = clampTime(Math.max(startMs, endMs), dur);
  if (hi <= lo) return { ...state };

  const { trimStartMs, trimEndMs } = normaliseTrim(state);
  const realCuts = normaliseCuts([...state.cuts, { startMs: lo, endMs: hi }], dur);
  const markers = collectSplitMarkers(state.cuts, trimStartMs, trimEndMs, realCuts);
  const cuts = [...realCuts, ...markers.map((ms) => ({ startMs: ms, endMs: ms }))].sort(compareRanges);

  const clampedPlayhead = clampTime(state.playheadMs, dur);
  const playheadMs = clampedPlayhead >= lo && clampedPlayhead < hi ? hi : clampedPlayhead;

  return {
    ...state,
    cuts,
    playheadMs,
  };
}

/**
 * Finds candidate silent ranges from a normalised amplitude envelope so they can be shown to the person
 * for review before any cut is applied.
 */
export function findSilenceCuts(envelope: readonly number[], durationMs: number, threshold = 0.05, minMs = 700): TimeRange[] {
  const dur = safeDuration(durationMs);
  if (dur <= 0 || envelope.length === 0) return [];
  if (!Number.isFinite(threshold) || threshold < 0) return [];

  const safeMinMs = Number.isFinite(minMs) && minMs > 0 ? minMs : 0;
  const stepMs = dur / envelope.length;
  const candidates: TimeRange[] = [];

  let runStart: number | null = null;
  for (let i = 0; i <= envelope.length; i += 1) {
    const sample = i < envelope.length ? envelope[i] : undefined;
    const isSilent = sample !== undefined && Number.isFinite(sample) && Math.abs(sample) <= threshold;

    if (isSilent && runStart === null) {
      runStart = i;
    } else if (!isSilent && runStart !== null) {
      const startMs = runStart * stepMs;
      const endMs = Math.min(dur, i * stepMs);
      if (endMs - startMs >= safeMinMs) {
        candidates.push({ startMs, endMs });
      }
      runStart = null;
    }
  }

  return candidates;
}

/** Moves to the nearest bookmark before or after the current playhead, or stays put when none exists. */
export function jumpToBookmark(state: TimelineState, direction: 'prev' | 'next'): number {
  const dur = safeDuration(state.durationMs);
  const playhead = clampTime(state.playheadMs, dur);

  const sorted = Array.from(new Set(state.bookmarks.filter((ms) => Number.isFinite(ms) && ms >= 0 && ms <= dur))).sort(
    (a, b) => a - b,
  );

  if (direction === 'next') {
    for (const ms of sorted) {
      if (ms > playhead) return ms;
    }
    return playhead;
  }

  for (let i = sorted.length - 1; i >= 0; i -= 1) {
    const ms = sorted[i];
    if (ms !== undefined && ms < playhead) return ms;
  }
  return playhead;
}

/** Handles transport, frame-stepping, and mark-in/out shortcuts for the timeline; returns `null` if unhandled. */
export function handleTimelineKey(state: TimelineState, key: string, fps = DEFAULT_FPS): TimelineKeyResult | null {
  const dur = safeDuration(state.durationMs);
  const safeFps = Number.isFinite(fps) && fps > 0 ? fps : DEFAULT_FPS;
  const frameMs = 1000 / safeFps;

  if (key === ' ' || key === 'Space' || key === 'Spacebar') {
    return { state, action: 'toggle-play' };
  }

  switch (key) {
    case 'j':
    case 'J':
      return { state, action: 'shuttle-back' };
    case 'k':
    case 'K':
      return { state, action: 'pause' };
    case 'l':
    case 'L':
      return { state, action: 'shuttle-forward' };
    case 'ArrowLeft':
      return {
        state: {
          ...state,
          playheadMs: clampTime(state.playheadMs - frameMs, dur),
        },
      };
    case 'ArrowRight':
      return {
        state: {
          ...state,
          playheadMs: clampTime(state.playheadMs + frameMs, dur),
        },
      };
    case 'i':
    case 'I':
      return {
        state: {
          ...state,
          markInMs: clampTime(state.playheadMs, dur),
        },
      };
    case 'o':
    case 'O':
      return {
        state: {
          ...state,
          markOutMs: clampTime(state.playheadMs, dur),
        },
      };
    default:
      return null;
  }
}
