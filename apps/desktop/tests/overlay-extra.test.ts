import { describe, expect, it } from 'vitest';
import {
  MAX_REPEAT_COUNT,
  MAX_REPEAT_SECONDS,
  MIN_FREE_BYTES,
  MIN_REPEAT_SECONDS,
  applyFreeShapeMask,
  clampRepeatSeconds,
  combineAreas,
  createRepeatState,
  fitToContent,
  pointInPolygon,
  stepRepeat,
  stopRepeat,
  type Point,
} from '@/capture/overlay/extra';

function makeImage(width: number, height: number, fill: [number, number, number, number] = [255, 255, 255, 255]): Uint8Array {
  const data = new Uint8Array(width * height * 4);
  for (let i = 0; i < data.length; i += 4) {
    data[i] = fill[0];
    data[i + 1] = fill[1];
    data[i + 2] = fill[2];
    data[i + 3] = fill[3];
  }
  return data;
}

function setPixel(data: Uint8Array, width: number, x: number, y: number, rgba: [number, number, number, number]): void {
  const offset = (y * width + x) * 4;
  data[offset] = rgba[0];
  data[offset + 1] = rgba[1];
  data[offset + 2] = rgba[2];
  data[offset + 3] = rgba[3];
}

function getPixel(data: Uint8Array | Uint8ClampedArray, width: number, x: number, y: number): [number, number, number, number] {
  const offset = (y * width + x) * 4;
  return [data[offset] ?? 0, data[offset + 1] ?? 0, data[offset + 2] ?? 0, data[offset + 3] ?? 0];
}

describe('free-shape polygon mask', () => {
  const square: readonly Point[] = [
    { x: 1, y: 1 },
    { x: 4, y: 1 },
    { x: 4, y: 4 },
    { x: 1, y: 4 },
  ];

  it('detects points inside and outside polygons via ray casting', () => {
    expect(pointInPolygon(2.5, 2.5, square)).toBe(true);
    expect(pointInPolygon(0.5, 0.5, square)).toBe(false);
    expect(pointInPolygon(4.5, 2.5, square)).toBe(false);
    expect(pointInPolygon(2.5, 2.5, [])).toBe(false);
    expect(
      pointInPolygon(2.5, 2.5, [
        { x: 0, y: 0 },
        { x: 4, y: 4 },
      ]),
    ).toBe(false);
    expect(pointInPolygon(Number.NaN, 2.5, square)).toBe(false);
  });

  it('keeps inside pixels, clears outside pixels, and does not mutate the input buffer', () => {
    const src = makeImage(6, 6, [12, 34, 56, 255]);
    setPixel(src, 6, 2, 2, [200, 100, 50, 220]);
    const snapshot = new Uint8Array(src);

    const masked = applyFreeShapeMask(src, 6, 6, square);

    expect(masked).toBeInstanceOf(Uint8ClampedArray);
    expect(src).toEqual(snapshot);
    expect(getPixel(masked, 6, 2, 2)).toEqual([200, 100, 50, 220]);
    expect(getPixel(masked, 6, 1, 1)).toEqual([12, 34, 56, 255]);
    expect(getPixel(masked, 6, 3, 3)).toEqual([12, 34, 56, 255]);
    expect(getPixel(masked, 6, 0, 0)).toEqual([0, 0, 0, 0]);
    expect(getPixel(masked, 6, 4, 2)).toEqual([0, 0, 0, 0]);
    expect(getPixel(masked, 6, 5, 5)).toEqual([0, 0, 0, 0]);
  });

  it('handles degenerate polygons and invalid dimensions safely', () => {
    const src = makeImage(2, 2, [10, 20, 30, 255]);
    const emptyMask = applyFreeShapeMask(src, 2, 2, [
      { x: 0, y: 0 },
      { x: 1, y: 1 },
    ]);
    expect(Array.from(emptyMask)).toEqual(new Array(16).fill(0));
    expect(applyFreeShapeMask(src, 0, 2, square).length).toBe(0);
    expect(applyFreeShapeMask(src, 2, 2, square).length).toBe(16);
    expect(applyFreeShapeMask(new Uint8Array(4), 2, 2, square).length).toBe(0);
  });

  it('masks concave polygons accurately', () => {
    const notch: readonly Point[] = [
      { x: 0, y: 0 },
      { x: 5, y: 0 },
      { x: 5, y: 5 },
      { x: 3, y: 5 },
      { x: 3, y: 2 },
      { x: 2, y: 2 },
      { x: 2, y: 5 },
      { x: 0, y: 5 },
    ];
    expect(pointInPolygon(1.5, 3.5, notch)).toBe(true);
    expect(pointInPolygon(2.5, 3.5, notch)).toBe(false);
    expect(pointInPolygon(2.5, 1.5, notch)).toBe(true);
  });
});

describe('combineAreas', () => {
  it('returns the bounding rectangle across valid areas', () => {
    expect(
      combineAreas([
        { x: 10, y: 20, w: 30, h: 40 },
        { x: 5, y: 50, w: 100, h: 25 },
      ]),
    ).toEqual({ x: 5, y: 20, w: 100, h: 55 });
  });

  it('ignores empty or non-finite areas and returns null when none are valid', () => {
    expect(combineAreas([])).toBeNull();
    expect(combineAreas([{ x: 0, y: 0, w: 0, h: 10 }])).toBeNull();
    expect(
      combineAreas([
        { x: Number.NaN, y: 0, w: 10, h: 10 },
        { x: 4, y: 6, w: 8, h: 12 },
        { x: 0, y: 0, w: -5, h: 10 },
      ]),
    ).toEqual({ x: 4, y: 6, w: 8, h: 12 });
  });
});

describe('fitToContent', () => {
  it('trims a uniform border around content using the corner colour and tolerance', () => {
    const data = makeImage(10, 8, [250, 250, 250, 255]);
    setPixel(data, 10, 0, 1, [252, 251, 249, 255]);
    setPixel(data, 10, 3, 2, [20, 40, 200, 255]);
    setPixel(data, 10, 7, 5, [10, 10, 10, 255]);

    expect(fitToContent(data, 10, 8, 2)).toEqual({ x: 3, y: 2, w: 5, h: 4 });
  });

  it('trims transparent borders around opaque content', () => {
    const data = makeImage(6, 6, [0, 0, 0, 0]);
    setPixel(data, 6, 2, 1, [255, 0, 0, 255]);
    setPixel(data, 6, 4, 3, [0, 255, 0, 128]);

    expect(fitToContent(data, 6, 6)).toEqual({ x: 2, y: 1, w: 3, h: 3 });
  });

  it('ignores transparent pixels inside an opaque uniform background', () => {
    const data = makeImage(5, 5, [255, 255, 255, 255]);
    setPixel(data, 5, 0, 4, [0, 0, 0, 0]);
    setPixel(data, 5, 2, 2, [0, 0, 0, 255]);

    expect(fitToContent(data, 5, 5)).toEqual({ x: 2, y: 2, w: 1, h: 1 });
  });

  it('returns null for uniform, all-transparent, 1x1, and empty images', () => {
    expect(fitToContent(makeImage(4, 4, [120, 120, 120, 255]), 4, 4)).toBeNull();
    expect(fitToContent(makeImage(4, 4, [0, 0, 0, 0]), 4, 4)).toBeNull();
    expect(fitToContent(makeImage(1, 1, [10, 20, 30, 255]), 1, 1)).toBeNull();
    expect(fitToContent(makeImage(1, 1, [0, 0, 0, 0]), 1, 1)).toBeNull();
    expect(fitToContent(new Uint8Array(0), 0, 0)).toBeNull();
    expect(fitToContent(new Uint8Array(4), 4, 4)).toBeNull();
  });
});

describe('repeat capture guard', () => {
  it('clamps repeat intervals between 2 and 60 seconds', () => {
    expect(clampRepeatSeconds(-5)).toBe(MIN_REPEAT_SECONDS);
    expect(clampRepeatSeconds(0)).toBe(MIN_REPEAT_SECONDS);
    expect(clampRepeatSeconds(1)).toBe(MIN_REPEAT_SECONDS);
    expect(clampRepeatSeconds(15)).toBe(15);
    expect(clampRepeatSeconds(60)).toBe(MAX_REPEAT_SECONDS);
    expect(clampRepeatSeconds(120)).toBe(MAX_REPEAT_SECONDS);
    expect(clampRepeatSeconds(Number.NaN)).toBe(MIN_REPEAT_SECONDS);

    expect(createRepeatState(1).intervalSeconds).toBe(MIN_REPEAT_SECONDS);
    expect(createRepeatState(99).intervalSeconds).toBe(MAX_REPEAT_SECONDS);
  });

  it('stops automatically at 500 pictures', () => {
    let state = createRepeatState(5);
    for (let i = 1; i < MAX_REPEAT_COUNT; i += 1) {
      const step = stepRepeat(state, MIN_FREE_BYTES);
      expect(step.take).toBe(true);
      expect(step.stopReason).toBeNull();
      expect(step.state.active).toBe(true);
      expect(step.state.count).toBe(i);
      state = step.state;
    }

    const last = stepRepeat(state, MIN_FREE_BYTES);
    expect(last.take).toBe(true);
    expect(last.stopReason).toBe('limit');
    expect(last.state.active).toBe(false);
    expect(last.state.count).toBe(MAX_REPEAT_COUNT);

    const extra = stepRepeat(last.state, MIN_FREE_BYTES);
    expect(extra.take).toBe(false);
    expect(extra.stopReason).toBe('limit');
    expect(extra.state.count).toBe(MAX_REPEAT_COUNT);
  });

  it('stops automatically when free space drops below 128 MiB', () => {
    const start = createRepeatState(10);
    const low = stepRepeat(start, MIN_FREE_BYTES - 1);
    expect(low.take).toBe(false);
    expect(low.stopReason).toBe('space');
    expect(low.state.active).toBe(false);
    expect(low.state.count).toBe(0);
    expect(start.active).toBe(true);

    const unknown = stepRepeat(createRepeatState(10), Number.NaN);
    expect(unknown.take).toBe(false);
    expect(unknown.stopReason).toBe('space');
  });

  it('stops automatically when closing and supports manual stop', () => {
    const closingStep = stepRepeat(createRepeatState(5), MIN_FREE_BYTES * 2, true);
    expect(closingStep.take).toBe(false);
    expect(closingStep.stopReason).toBe('closing');
    expect(closingStep.state.active).toBe(false);

    const active = createRepeatState(5);
    const taken = stepRepeat(active, MIN_FREE_BYTES * 2).state;
    const stopped = stopRepeat(taken);
    expect(taken.active).toBe(true);
    expect(stopped.active).toBe(false);
    expect(stopped.count).toBe(1);
    expect(stopped.stopReason).toBeNull();

    const afterStop = stepRepeat(stopped, MIN_FREE_BYTES * 2);
    expect(afterStop.take).toBe(false);
    expect(afterStop.stopReason).toBeNull();
  });
});
