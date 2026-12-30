import { describe, expect, it } from 'vitest';
import {
  ZOOM_MAX_SCALE,
  ZOOM_MIN_SCALE,
  addZoom,
  enforceNoOverlap,
  moveZoom,
  removeZoom,
  setZoomsEnabled,
  stretchZoom,
  updateZoom,
  visibleTrackControls,
  type ZoomBlock,
  type ZoomTrackState,
} from '@/capture/studio/zooms';

function assertNoOverlaps(zooms: readonly ZoomBlock[], durationMs: number) {
  for (let i = 0; i < zooms.length; i += 1) {
    const z = zooms[i]!;
    expect(z.startMs).toBeGreaterThanOrEqual(0);
    expect(z.endMs).toBeLessThanOrEqual(durationMs);
    expect(z.endMs).toBeGreaterThan(z.startMs);
    expect(z.cx).toBeGreaterThanOrEqual(0);
    expect(z.cx).toBeLessThanOrEqual(1);
    expect(z.cy).toBeGreaterThanOrEqual(0);
    expect(z.cy).toBeLessThanOrEqual(1);
    expect(z.scale).toBeGreaterThanOrEqual(ZOOM_MIN_SCALE);
    expect(z.scale).toBeLessThanOrEqual(ZOOM_MAX_SCALE);
    if (i > 0) {
      expect(z.startMs).toBeGreaterThanOrEqual(zooms[i - 1]!.endMs);
    }
  }
}

function emptyState(): ZoomTrackState {
  return { enabled: true, zooms: [], savedWhenDisabled: [] };
}

describe('enforceNoOverlap', () => {
  it('sorts blocks, trims overlaps, clamps scales and centers, and drops empty ranges', () => {
    const input: ZoomBlock[] = [
      { id: 'late', startMs: 3000, endMs: 12000, cx: 1.8, cy: -0.4, scale: 9.5 },
      { id: 'empty', startMs: 2500, endMs: 2500, cx: 0.5, cy: 0.5, scale: 2 },
      { id: 'inverted', startMs: 5000, endMs: 4000, cx: 0.5, cy: 0.5, scale: 2 },
      { id: 'nan', startMs: Number.NaN, endMs: 1000, cx: 0.5, cy: 0.5, scale: 2 },
      { id: 'first', startMs: -500, endMs: 4000, cx: Number.NaN, cy: Number.POSITIVE_INFINITY, scale: 0.2, auto: true },
      { id: 'swallowed', startMs: 1000, endMs: 2000, cx: 0.5, cy: 0.5, scale: 2 },
    ];

    const result = enforceNoOverlap(input, 10000);
    assertNoOverlaps(result, 10000);
    expect(result).toEqual([
      { id: 'first', startMs: 0, endMs: 4000, cx: 0.5, cy: 1, scale: ZOOM_MIN_SCALE, auto: true },
      { id: 'late', startMs: 4000, endMs: 10000, cx: 1, cy: 0, scale: ZOOM_MAX_SCALE },
    ]);
    // Input array and items must remain untouched.
    expect(input[4]?.startMs).toBe(-500);
    expect(input[0]?.scale).toBe(9.5);
  });

  it('returns an empty list for zero or invalid durations', () => {
    const block: ZoomBlock = { id: 'a', startMs: 0, endMs: 1000, cx: 0.5, cy: 0.5, scale: 2 };
    expect(enforceNoOverlap([block], 0)).toEqual([]);
    expect(enforceNoOverlap([block], -50)).toEqual([]);
    expect(enforceNoOverlap([block], Number.NaN)).toEqual([]);
  });
});

describe('zoom track edits', () => {
  const duration = 10000;

  it('enforces non-overlap and clamps values when adding zooms', () => {
    let state = emptyState();
    state = addZoom(state, { id: 'a', startMs: 1000, endMs: 3000, cx: 0.2, cy: 0.3, scale: 1.8 }, duration);
    state = addZoom(state, { id: 'b', startMs: 2000, endMs: 5000, cx: 1.4, cy: -0.2, scale: 6 }, duration);
    state = addZoom(state, { id: 'c', startMs: 1500, endMs: 2500, cx: 0.5, cy: 0.5, scale: 2 }, duration);

    assertNoOverlaps(state.zooms, duration);
    expect(state.zooms).toEqual([
      { id: 'a', startMs: 1000, endMs: 3000, cx: 0.2, cy: 0.3, scale: 1.8 },
      { id: 'b', startMs: 3000, endMs: 5000, cx: 1, cy: 0, scale: ZOOM_MAX_SCALE },
    ]);
  });

  it('replaces an existing block when adding with the same id', () => {
    let state = addZoom(emptyState(), { id: 'a', startMs: 1000, endMs: 3000, cx: 0.5, cy: 0.5, scale: 2 }, duration);
    state = addZoom(state, { id: 'a', startMs: 4000, endMs: 6000, cx: 0.1, cy: 0.9, scale: 3 }, duration);
    expect(state.zooms).toEqual([{ id: 'a', startMs: 4000, endMs: 6000, cx: 0.1, cy: 0.9, scale: 3 }]);
  });

  it('moves a zoom within timeline bounds without overlapping neighbors', () => {
    let state = emptyState();
    state = addZoom(state, { id: 'left', startMs: 0, endMs: 1500, cx: 0.5, cy: 0.5, scale: 1.5 }, duration);
    state = addZoom(state, { id: 'mid', startMs: 2500, endMs: 4000, cx: 0.5, cy: 0.5, scale: 2 }, duration);
    state = addZoom(state, { id: 'right', startMs: 5500, endMs: 7000, cx: 0.5, cy: 0.5, scale: 2.5 }, duration);

    // Push past right neighbor: stops flush at 5500 while preserving length (1500 ms).
    state = moveZoom(state, 'mid', 3000, duration);
    assertNoOverlaps(state.zooms, duration);
    expect(state.zooms[1]).toEqual({ id: 'mid', startMs: 4000, endMs: 5500, cx: 0.5, cy: 0.5, scale: 2 });

    // Push past left neighbor: stops flush at 1500 while preserving length (1500 ms).
    state = moveZoom(state, 'mid', -5000, duration);
    assertNoOverlaps(state.zooms, duration);
    expect(state.zooms[1]).toEqual({ id: 'mid', startMs: 1500, endMs: 3000, cx: 0.5, cy: 0.5, scale: 2 });

    // Push past end of timeline: clamps to duration.
    state = moveZoom(state, 'right', 9000, duration);
    assertNoOverlaps(state.zooms, duration);
    expect(state.zooms[2]).toEqual({ id: 'right', startMs: 8500, endMs: 10000, cx: 0.5, cy: 0.5, scale: 2.5 });
  });

  it('stretches start and end edges without overlapping neighbors and drops collapsed blocks', () => {
    let state = emptyState();
    state = addZoom(state, { id: 'a', startMs: 1000, endMs: 2000, cx: 0.5, cy: 0.5, scale: 2 }, duration);
    state = addZoom(state, { id: 'b', startMs: 3000, endMs: 5000, cx: 0.5, cy: 0.5, scale: 2 }, duration);
    state = addZoom(state, { id: 'c', startMs: 7000, endMs: 8000, cx: 0.5, cy: 0.5, scale: 2 }, duration);

    state = stretchZoom(state, 'b', 'start', 500, duration);
    assertNoOverlaps(state.zooms, duration);
    expect(state.zooms[1]).toEqual({ id: 'b', startMs: 2000, endMs: 5000, cx: 0.5, cy: 0.5, scale: 2 });

    state = stretchZoom(state, 'b', 'end', 9500, duration);
    assertNoOverlaps(state.zooms, duration);
    expect(state.zooms[1]).toEqual({ id: 'b', startMs: 2000, endMs: 7000, cx: 0.5, cy: 0.5, scale: 2 });

    // Collapsing start to or past end removes the empty range.
    state = stretchZoom(state, 'b', 'start', 8000, duration);
    assertNoOverlaps(state.zooms, duration);
    expect(state.zooms.map((z) => z.id)).toEqual(['a', 'c']);
  });

  it('updates fields, clamps values, and removes overlaps', () => {
    let state = emptyState();
    state = addZoom(state, { id: 'a', startMs: 1000, endMs: 3000, cx: 0.5, cy: 0.5, scale: 2 }, duration);
    state = addZoom(state, { id: 'b', startMs: 4000, endMs: 6000, cx: 0.5, cy: 0.5, scale: 2 }, duration);

    state = updateZoom(state, 'a', { endMs: 5000, cx: -1, cy: 2, scale: 0.5 }, duration);
    assertNoOverlaps(state.zooms, duration);
    expect(state.zooms).toEqual([
      { id: 'a', startMs: 1000, endMs: 5000, cx: 0, cy: 1, scale: ZOOM_MIN_SCALE },
      { id: 'b', startMs: 5000, endMs: 6000, cx: 0.5, cy: 0.5, scale: 2 },
    ]);

    // Collapsing via update drops the block.
    state = updateZoom(state, 'a', { startMs: 5500, endMs: 5500 }, duration);
    assertNoOverlaps(state.zooms, duration);
    expect(state.zooms.map((z) => z.id)).toEqual(['b']);
  });

  it('removes a zoom by id', () => {
    let state = emptyState();
    state = addZoom(state, { id: 'a', startMs: 0, endMs: 1000, cx: 0.5, cy: 0.5, scale: 2 }, duration);
    state = addZoom(state, { id: 'b', startMs: 2000, endMs: 3000, cx: 0.5, cy: 0.5, scale: 2 }, duration);

    state = removeZoom(state, 'a');
    expect(state.zooms.map((z) => z.id)).toEqual(['b']);
    expect(removeZoom(state, 'missing').zooms.map((z) => z.id)).toEqual(['b']);
  });
});

describe('setZoomsEnabled', () => {
  it('saves the exact zooms when turned off and restores the exact same ones when turned back on', () => {
    const initial: ZoomBlock[] = [
      { id: 'auto-1', startMs: 500, endMs: 2250, cx: 0.31, cy: 0.64, scale: 1.75, auto: true },
      { id: 'manual-2', startMs: 4100, endMs: 7800, cx: 0.82, cy: 0.25, scale: 3.2 },
    ];
    const onState: ZoomTrackState = { enabled: true, zooms: initial, savedWhenDisabled: [] };

    const offState = setZoomsEnabled(onState, false);
    expect(offState.enabled).toBe(false);
    expect(offState.zooms).toEqual([]);
    expect(offState.savedWhenDisabled).toEqual(initial);

    // Mutating the original array or objects must not alter saved zooms.
    initial[0]!.scale = 4;
    initial.push({ id: 'extra', startMs: 8000, endMs: 9000, cx: 0.5, cy: 0.5, scale: 2 });

    // Turning off again is idempotent and must not wipe saved zooms.
    const offAgain = setZoomsEnabled(offState, false);
    expect(offAgain.savedWhenDisabled).toHaveLength(2);
    expect(offAgain.savedWhenDisabled[0]?.scale).toBe(1.75);

    const restored = setZoomsEnabled(offAgain, true);
    expect(restored.enabled).toBe(true);
    expect(restored.savedWhenDisabled).toEqual([]);
    expect(restored.zooms).toEqual([
      { id: 'auto-1', startMs: 500, endMs: 2250, cx: 0.31, cy: 0.64, scale: 1.75, auto: true },
      { id: 'manual-2', startMs: 4100, endMs: 7800, cx: 0.82, cy: 0.25, scale: 3.2 },
    ]);
    expect(Object.prototype.hasOwnProperty.call(restored.zooms[1], 'auto')).toBe(false);

    // Turning on when already on keeps current zooms intact.
    const onAgain = setZoomsEnabled(restored, true);
    expect(onAgain.zooms).toEqual(restored.zooms);
  });
});

describe('visibleTrackControls', () => {
  it('hides pointer and key controls when the take lacks those tracks', () => {
    expect(visibleTrackControls({ hasPointer: false, hasKeys: false })).toEqual({
      showPointer: false,
      showKeys: false,
    });
    expect(visibleTrackControls({ hasPointer: true, hasKeys: false })).toEqual({
      showPointer: true,
      showKeys: false,
    });
    expect(visibleTrackControls({ hasPointer: false, hasKeys: true })).toEqual({
      showPointer: false,
      showKeys: true,
    });
    expect(visibleTrackControls({ hasPointer: true, hasKeys: true })).toEqual({
      showPointer: true,
      showKeys: true,
    });
  });
});
