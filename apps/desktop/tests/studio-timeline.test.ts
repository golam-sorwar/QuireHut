import { describe, expect, it } from 'vitest';
import {
  cutRange,
  findSilenceCuts,
  handleTimelineKey,
  jumpToBookmark,
  keptSegments,
  normaliseCuts,
  outputDurationMs,
  outputToSourceMs,
  sourceToOutputMs,
  splitAt,
  type TimelineState,
} from '@/capture/studio/timeline';

function makeState(overrides: Partial<TimelineState> = {}): TimelineState {
  return {
    durationMs: 10_000,
    trimStartMs: 0,
    trimEndMs: 10_000,
    cuts: [],
    speed: 1,
    bookmarks: [],
    playheadMs: 0,
    markInMs: null,
    markOutMs: null,
    zoom: 1,
    ...overrides,
  };
}

describe('normaliseCuts', () => {
  it('sorts, clamps, drops invalid ranges, and merges overlapping or touching cuts', () => {
    const result = normaliseCuts(
      [
        { startMs: 6_000, endMs: 7_000 },
        { startMs: -500, endMs: 1_000 },
        { startMs: 2_500, endMs: 4_000 },
        { startMs: 2_000, endMs: 3_000 },
        { startMs: 4_000, endMs: 4_500 },
        { startMs: 5_000, endMs: 5_000 },
        { startMs: 5_500, endMs: 5_200 },
        { startMs: Number.NaN, endMs: 2_000 },
        { startMs: 9_000, endMs: 12_000 },
      ],
      10_000,
    );

    expect(result).toEqual([
      { startMs: 0, endMs: 1_000 },
      { startMs: 2_000, endMs: 4_500 },
      { startMs: 6_000, endMs: 7_000 },
      { startMs: 9_000, endMs: 10_000 },
    ]);
  });

  it('returns an empty list for zero or invalid durations', () => {
    expect(normaliseCuts([{ startMs: 100, endMs: 500 }], 0)).toEqual([]);
    expect(normaliseCuts([{ startMs: 100, endMs: 500 }], -100)).toEqual([]);
  });
});

describe('keptSegments, outputDurationMs and time mapping', () => {
  it('maps times accurately before, between, and after overlapping cuts', () => {
    const state = makeState({
      durationMs: 10_000,
      cuts: [
        { startMs: 2_000, endMs: 3_500 },
        { startMs: 3_000, endMs: 4_000 },
        { startMs: 7_000, endMs: 8_000 },
      ],
    });

    expect(keptSegments(state)).toEqual([
      { srcStartMs: 0, srcEndMs: 2_000, outStartMs: 0, outEndMs: 2_000 },
      { srcStartMs: 4_000, srcEndMs: 7_000, outStartMs: 2_000, outEndMs: 5_000 },
      { srcStartMs: 8_000, srcEndMs: 10_000, outStartMs: 5_000, outEndMs: 7_000 },
    ]);
    expect(outputDurationMs(state)).toBe(7_000);

    expect(sourceToOutputMs(state, 0)).toBe(0);
    expect(sourceToOutputMs(state, 1_500)).toBe(1_500);
    expect(sourceToOutputMs(state, 2_000)).toBeNull();
    expect(sourceToOutputMs(state, 3_250)).toBeNull();
    expect(sourceToOutputMs(state, 4_000)).toBe(2_000);
    expect(sourceToOutputMs(state, 5_500)).toBe(3_500);
    expect(sourceToOutputMs(state, 7_500)).toBeNull();
    expect(sourceToOutputMs(state, 8_000)).toBe(5_000);
    expect(sourceToOutputMs(state, 10_000)).toBe(7_000);

    expect(outputToSourceMs(state, -100)).toBe(0);
    expect(outputToSourceMs(state, 0)).toBe(0);
    expect(outputToSourceMs(state, 1_500)).toBe(1_500);
    expect(outputToSourceMs(state, 2_000)).toBe(4_000);
    expect(outputToSourceMs(state, 3_500)).toBe(5_500);
    expect(outputToSourceMs(state, 5_000)).toBe(8_000);
    expect(outputToSourceMs(state, 7_000)).toBe(10_000);
    expect(outputToSourceMs(state, 9_999)).toBe(10_000);
  });

  it('respects trim and speed across 0.5x, 1x, and 2x and clamps extreme speeds', () => {
    const base = makeState({
      durationMs: 10_000,
      trimStartMs: 1_000,
      trimEndMs: 9_000,
      cuts: [
        { startMs: 0, endMs: 2_000 },
        { startMs: 5_000, endMs: 6_000 },
        { startMs: 8_500, endMs: 10_000 },
      ],
    });
    // Kept source: [2000, 5000] (3000ms) + [6000, 8500] (2500ms) = 5500ms.
    expect(outputDurationMs({ ...base, speed: 1 })).toBe(5_500);
    expect(outputDurationMs({ ...base, speed: 0.5 })).toBe(11_000);
    expect(outputDurationMs({ ...base, speed: 2 })).toBe(2_750);

    // Speed clamps to 0.25..=4.0.
    expect(outputDurationMs({ ...base, speed: 0.1 })).toBe(5_500 / 0.25);
    expect(outputDurationMs({ ...base, speed: 0 })).toBe(5_500 / 0.25);
    expect(outputDurationMs({ ...base, speed: 8 })).toBe(5_500 / 4.0);

    // Trimmed endpoints map to null.
    expect(sourceToOutputMs({ ...base, speed: 2 }, 1_000)).toBeNull();
    expect(sourceToOutputMs({ ...base, speed: 2 }, 9_000)).toBeNull();
    expect(sourceToOutputMs({ ...base, speed: 2 }, 2_000)).toBe(0);
    expect(sourceToOutputMs({ ...base, speed: 2 }, 3_000)).toBe(500);
    expect(sourceToOutputMs({ ...base, speed: 2 }, 7_000)).toBe(2_000);
    expect(outputToSourceMs({ ...base, speed: 0.5 }, 2_000)).toBe(3_000);
  });

  it('round-trips sourceToOutputMs and outputToSourceMs for all kept timestamps', () => {
    const state = makeState({
      durationMs: 12_000,
      trimStartMs: 500,
      trimEndMs: 11_500,
      cuts: [
        { startMs: 1_800, endMs: 2_600 },
        { startMs: 2_200, endMs: 3_100 },
        { startMs: 6_400, endMs: 7_200 },
      ],
      speed: 1.5,
    });

    const totalOut = outputDurationMs(state);
    for (let out = 0; out <= totalOut; out += 250) {
      const src = outputToSourceMs(state, out);
      const back = sourceToOutputMs(state, src);
      expect(back).not.toBeNull();
      expect(back!).toBeCloseTo(out, 6);
    }

    for (const src of [500, 1_000, 1_799, 3_100, 5_000, 6_399, 7_200, 10_000, 11_500]) {
      const out = sourceToOutputMs(state, src);
      expect(out).not.toBeNull();
      expect(outputToSourceMs(state, out!)).toBeCloseTo(src, 6);
    }

    expect(sourceToOutputMs(state, 499)).toBeNull();
    expect(sourceToOutputMs(state, 1_800)).toBeNull();
    expect(sourceToOutputMs(state, 2_500)).toBeNull();
    expect(sourceToOutputMs(state, 6_800)).toBeNull();
    expect(sourceToOutputMs(state, 11_501)).toBeNull();
  });

  it('returns empty output when trim collapses or cuts cover the whole clip', () => {
    const state = makeState({
      durationMs: 5_000,
      cuts: [{ startMs: 0, endMs: 5_000 }],
    });
    expect(keptSegments(state)).toEqual([]);
    expect(outputDurationMs(state)).toBe(0);
    expect(sourceToOutputMs(state, 2_500)).toBeNull();
    expect(outputToSourceMs(state, 100)).toBe(0);
  });
});

describe('splitAt and cutRange', () => {
  it('records split boundaries without removing media or duplicating entries', () => {
    const initial = makeState({
      durationMs: 10_000,
      trimStartMs: 500,
      trimEndMs: 9_500,
      cuts: [{ startMs: 2_000, endMs: 3_000 }],
    });

    const once = splitAt(initial, 5_000);
    expect(once).toEqual([
      { startMs: 2_000, endMs: 3_000 },
      { startMs: 5_000, endMs: 5_000 },
    ]);

    const afterOnce = { ...initial, cuts: once };
    expect(outputDurationMs(afterOnce)).toBe(outputDurationMs(initial));
    expect(sourceToOutputMs(afterOnce, 5_000)).toBe(sourceToOutputMs(initial, 5_000));

    // Idempotent and preserves prior split markers when splitting elsewhere.
    expect(splitAt(afterOnce, 5_000)).toEqual(once);
    expect(splitAt(afterOnce, 7_500)).toEqual([
      { startMs: 2_000, endMs: 3_000 },
      { startMs: 5_000, endMs: 5_000 },
      { startMs: 7_500, endMs: 7_500 },
    ]);

    // Ignores trim boundaries and points inside existing cuts.
    expect(splitAt(afterOnce, 500)).toEqual(once);
    expect(splitAt(afterOnce, 9_500)).toEqual(once);
    expect(splitAt(afterOnce, 2_500)).toEqual(once);
  });

  it('cuts a range cleanly without mutating input state and advances a cut playhead', () => {
    const initial = makeState({
      durationMs: 10_000,
      cuts: [{ startMs: 1_000, endMs: 2_000 }],
      playheadMs: 3_500,
    });

    const updated = cutRange(initial, 5_000, 3_000);
    expect(updated.cuts).toEqual([
      { startMs: 1_000, endMs: 2_000 },
      { startMs: 3_000, endMs: 5_000 },
    ]);
    expect(updated.playheadMs).toBe(5_000);
    expect(initial.cuts).toEqual([{ startMs: 1_000, endMs: 2_000 }]);
    expect(initial.playheadMs).toBe(3_500);

    // Preserves non-swallowed split markers.
    const withSplit = { ...initial, cuts: splitAt(initial, 7_000) };
    const afterCut = cutRange(withSplit, 3_000, 4_000);
    expect(afterCut.cuts).toEqual([
      { startMs: 1_000, endMs: 2_000 },
      { startMs: 3_000, endMs: 4_000 },
      { startMs: 7_000, endMs: 7_000 },
    ]);

    // Empty cut is a no-op.
    expect(cutRange(initial, 4_000, 4_000)).toEqual(initial);
  });
});

describe('findSilenceCuts', () => {
  it('returns candidate silence ranges meeting threshold and minimum duration without cutting', () => {
    // 10 samples across 10_000ms => 1_000ms per sample.
    const envelope = [0.4, 0.02, 0.01, 0.3, 0.04, 0.5, 0.0, 0.05, 0.03, 0.2];
    const candidates = findSilenceCuts(envelope, 10_000, 0.05, 1_500);

    expect(candidates).toEqual([
      { startMs: 1_000, endMs: 3_000 },
      { startMs: 6_000, endMs: 9_000 },
    ]);
  });

  it('uses default threshold (0.05) and minimum duration (700ms)', () => {
    // 10 samples across 2_000ms => 200ms per sample.
    const envelope = [0.3, 0.02, 0.02, 0.02, 0.4, 0.01, 0.01, 0.01, 0.01, 0.3];
    // Run 1 is 600ms (filtered out), run 2 is 800ms (kept).
    expect(findSilenceCuts(envelope, 2_000)).toEqual([{ startMs: 1_000, endMs: 1_800 }]);
  });

  it('handles silence at the very end and empty inputs', () => {
    expect(findSilenceCuts([0.5, 0.0, 0.0], 3_000, 0.05, 700)).toEqual([{ startMs: 1_000, endMs: 3_000 }]);
    expect(findSilenceCuts([], 5_000)).toEqual([]);
    expect(findSilenceCuts([0, 0], 0)).toEqual([]);
  });
});

describe('jumpToBookmark', () => {
  it('jumps to the nearest previous or next bookmark and stays put at edges', () => {
    const state = makeState({
      durationMs: 10_000,
      bookmarks: [8_000, 2_000, 5_000, 2_000, -100, 15_000],
      playheadMs: 5_000,
    });

    expect(jumpToBookmark(state, 'next')).toBe(8_000);
    expect(jumpToBookmark(state, 'prev')).toBe(2_000);
    expect(jumpToBookmark({ ...state, playheadMs: 1_000 }, 'next')).toBe(2_000);
    expect(jumpToBookmark({ ...state, playheadMs: 1_000 }, 'prev')).toBe(1_000);
    expect(jumpToBookmark({ ...state, playheadMs: 8_500 }, 'next')).toBe(8_500);
    expect(jumpToBookmark({ ...state, playheadMs: 8_500 }, 'prev')).toBe(8_000);
  });
});

describe('handleTimelineKey', () => {
  it('handles Space, J/K/L shuttle keys, ArrowLeft/ArrowRight frame stepping, and I/O marks', () => {
    const state = makeState({ durationMs: 10_000, playheadMs: 1_000 });

    expect(handleTimelineKey(state, ' ')).toEqual({ state, action: 'toggle-play' });
    expect(handleTimelineKey(state, 'Space')).toEqual({ state, action: 'toggle-play' });
    expect(handleTimelineKey(state, 'j')).toEqual({ state, action: 'shuttle-back' });
    expect(handleTimelineKey(state, 'J')).toEqual({ state, action: 'shuttle-back' });
    expect(handleTimelineKey(state, 'k')).toEqual({ state, action: 'pause' });
    expect(handleTimelineKey(state, 'K')).toEqual({ state, action: 'pause' });
    expect(handleTimelineKey(state, 'l')).toEqual({ state, action: 'shuttle-forward' });
    expect(handleTimelineKey(state, 'L')).toEqual({ state, action: 'shuttle-forward' });

    const left = handleTimelineKey(state, 'ArrowLeft', 25);
    expect(left?.action).toBeUndefined();
    expect(left?.state.playheadMs).toBe(960);

    const right = handleTimelineKey(state, 'ArrowRight', 25);
    expect(right?.action).toBeUndefined();
    expect(right?.state.playheadMs).toBe(1_040);

    // Default fps is 30.
    const defaultStep = handleTimelineKey(state, 'ArrowRight');
    expect(defaultStep?.state.playheadMs).toBeCloseTo(1_000 + 1_000 / 30, 6);

    // Clamps frame stepping at start and end.
    expect(handleTimelineKey({ ...state, playheadMs: 10 }, 'ArrowLeft', 30)?.state.playheadMs).toBe(0);
    expect(handleTimelineKey({ ...state, playheadMs: 9_990 }, 'ArrowRight', 30)?.state.playheadMs).toBe(10_000);

    // Mark in and mark out.
    const markIn = handleTimelineKey({ ...state, playheadMs: 2_345 }, 'i');
    expect(markIn?.state.markInMs).toBe(2_345);
    expect(markIn?.state.markOutMs).toBeNull();

    const markOut = handleTimelineKey({ ...markIn!.state, playheadMs: 6_789 }, 'O');
    expect(markOut?.state.markInMs).toBe(2_345);
    expect(markOut?.state.markOutMs).toBe(6_789);

    // Original state is never mutated.
    expect(state.playheadMs).toBe(1_000);
    expect(state.markInMs).toBeNull();
    expect(state.markOutMs).toBeNull();

    // Unhandled keys return null.
    expect(handleTimelineKey(state, 'x')).toBeNull();
  });
});
