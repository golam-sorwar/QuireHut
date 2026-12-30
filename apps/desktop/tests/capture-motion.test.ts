import { describe, expect, it } from 'vitest';
import rawFixture from './fixtures/capture-motion.json';
import {
  autoZooms,
  cameraAwayFromPointer,
  clampViewport,
  easeInOutCubic,
  smoothPointerAt,
  viewportAt,
  type CameraSlot,
  type PointerSample,
  type Viewport,
  type ZoomWindow,
} from '@/capture/studio/motion';

type MotionFixture = {
  tolerance: number;
  cases: Array<{
    name: string;
    durationMs: number;
    samples: PointerSample[];
    zooms: ZoomWindow[];
    viewportChecks: Array<{ timeMs: number; expected: Viewport }>;
    pointerChecks: Array<{ timeMs: number; expected: { x: number; y: number; click: boolean } }>;
    cameraChecks: Array<{
      pointerX: number;
      pointerY: number;
      camW: number;
      camH: number;
      margin: number;
      expected: CameraSlot;
    }>;
  }>;
};

const fixture = rawFixture as MotionFixture;
const TOL = fixture.tolerance;

function expectClose(actual: number, expected: number, label: string, tolerance = TOL) {
  expect(Math.abs(actual - expected), `${label}: expected ${expected}, got ${actual}`).toBeLessThanOrEqual(tolerance);
}

function expectViewportInsideUnit(vp: Viewport, label: string) {
  expect(vp.scale, `${label} scale`).toBeGreaterThanOrEqual(1);
  expect(vp.left, `${label} left`).toBeGreaterThanOrEqual(0);
  expect(vp.top, `${label} top`).toBeGreaterThanOrEqual(0);
  expect(vp.width, `${label} width`).toBeGreaterThan(0);
  expect(vp.height, `${label} height`).toBeGreaterThan(0);
  expect(vp.left + vp.width, `${label} right`).toBeLessThanOrEqual(1 + 1e-12);
  expect(vp.top + vp.height, `${label} bottom`).toBeLessThanOrEqual(1 + 1e-12);
  expectClose(vp.cx, vp.left + vp.width / 2, `${label} cx`, 1e-9);
  expectClose(vp.cy, vp.top + vp.height / 2, `${label} cy`, 1e-9);
}

describe('shared capture-motion fixture', () => {
  it('contains all five required cases', () => {
    expect(fixture.cases.map((entry) => entry.name)).toEqual([
      'no_clicks',
      'one_click',
      'many_clicks',
      'corner_click',
      'short_video',
    ]);
  });

  for (const entry of fixture.cases) {
    describe(entry.name, () => {
      it('matches zooms, viewports, pointer motion, and camera placement within 0.001', () => {
        const zooms = autoZooms(entry.samples, entry.durationMs);
        expect(zooms.length).toBe(entry.zooms.length);
        for (let i = 0; i < zooms.length; i += 1) {
          const actual = zooms[i];
          const expected = entry.zooms[i];
          expect(actual).toBeDefined();
          expect(expected).toBeDefined();
          if (!actual || !expected) continue;
          expectClose(actual.startMs, expected.startMs, `${entry.name} zoom[${i}].startMs`);
          expectClose(actual.endMs, expected.endMs, `${entry.name} zoom[${i}].endMs`);
          expectClose(actual.cx, expected.cx, `${entry.name} zoom[${i}].cx`);
          expectClose(actual.cy, expected.cy, `${entry.name} zoom[${i}].cy`);
          expectClose(actual.scale, expected.scale, `${entry.name} zoom[${i}].scale`);
        }

        for (const check of entry.viewportChecks) {
          const actual = viewportAt(check.timeMs, zooms);
          expectClose(actual.cx, check.expected.cx, `${entry.name} vp(${check.timeMs}).cx`);
          expectClose(actual.cy, check.expected.cy, `${entry.name} vp(${check.timeMs}).cy`);
          expectClose(actual.scale, check.expected.scale, `${entry.name} vp(${check.timeMs}).scale`);
          expectClose(actual.left, check.expected.left, `${entry.name} vp(${check.timeMs}).left`);
          expectClose(actual.top, check.expected.top, `${entry.name} vp(${check.timeMs}).top`);
          expectClose(actual.width, check.expected.width, `${entry.name} vp(${check.timeMs}).width`);
          expectClose(actual.height, check.expected.height, `${entry.name} vp(${check.timeMs}).height`);
        }

        for (const check of entry.pointerChecks) {
          const actual = smoothPointerAt(check.timeMs, entry.samples);
          expectClose(actual.x, check.expected.x, `${entry.name} ptr(${check.timeMs}).x`);
          expectClose(actual.y, check.expected.y, `${entry.name} ptr(${check.timeMs}).y`);
          expect(actual.click).toBe(check.expected.click);
        }

        for (const check of entry.cameraChecks) {
          const actual = cameraAwayFromPointer(check.pointerX, check.pointerY, check.camW, check.camH, check.margin);
          expectClose(actual.x, check.expected.x, `${entry.name} cam.x`);
          expectClose(actual.y, check.expected.y, `${entry.name} cam.y`);
          expectClose(actual.w, check.expected.w, `${entry.name} cam.w`);
          expectClose(actual.h, check.expected.h, `${entry.name} cam.h`);
        }
      });

      it('preserves motion invariants across the entire clip', () => {
        const zooms = autoZooms(entry.samples, entry.durationMs);

        for (let i = 0; i < zooms.length; i += 1) {
          const zoom = zooms[i];
          if (!zoom) continue;
          expect(zoom.startMs).toBeGreaterThanOrEqual(0);
          expect(zoom.endMs).toBeLessThanOrEqual(entry.durationMs);
          expect(zoom.endMs).toBeGreaterThan(zoom.startMs);
          expectViewportInsideUnit(clampViewport(zoom.cx, zoom.cy, zoom.scale), `${entry.name} zoom[${i}]`);
          if (i > 0) {
            const prev = zooms[i - 1];
            if (prev) {
              expect(zoom.startMs, `${entry.name} zoom[${i}] must not overlap previous`).toBeGreaterThan(prev.endMs);
            }
          }
        }

        for (let step = 0; step <= 100; step += 1) {
          const t = (entry.durationMs * step) / 100;
          expectViewportInsideUnit(viewportAt(t, zooms), `${entry.name} t=${t}`);
        }

        for (const sample of entry.samples) {
          if (!sample.click) continue;
          const vp = viewportAt(sample.tMs, zooms);
          expectViewportInsideUnit(vp, `${entry.name} click@${sample.tMs}`);
          expect(sample.x, `${entry.name} click@${sample.tMs} x > left`).toBeGreaterThan(vp.left);
          expect(sample.x, `${entry.name} click@${sample.tMs} x < right`).toBeLessThan(vp.left + vp.width);
          expect(sample.y, `${entry.name} click@${sample.tMs} y > top`).toBeGreaterThan(vp.top);
          expect(sample.y, `${entry.name} click@${sample.tMs} y < bottom`).toBeLessThan(vp.top + vp.height);

          const ptr = smoothPointerAt(sample.tMs, entry.samples);
          expect(ptr.x).toBeCloseTo(sample.x, 9);
          expect(ptr.y).toBeCloseTo(sample.y, 9);
          expect(ptr.click).toBe(true);
        }

        for (const check of entry.cameraChecks) {
          const slot = cameraAwayFromPointer(check.pointerX, check.pointerY, check.camW, check.camH, check.margin);
          expect(slot.x).toBeGreaterThanOrEqual(0);
          expect(slot.y).toBeGreaterThanOrEqual(0);
          expect(slot.x + slot.w).toBeLessThanOrEqual(1 + 1e-12);
          expect(slot.y + slot.h).toBeLessThanOrEqual(1 + 1e-12);
          const covers =
            check.pointerX >= slot.x &&
            check.pointerX <= slot.x + slot.w &&
            check.pointerY >= slot.y &&
            check.pointerY <= slot.y + slot.h;
          expect(covers, `${entry.name} camera must stay clear of pointer`).toBe(false);
        }
      });
    });
  }
});

describe('motion formula edge cases', () => {
  it('clamps and balances easeInOutCubic', () => {
    expect(easeInOutCubic(-1)).toBe(0);
    expect(easeInOutCubic(0)).toBe(0);
    expect(easeInOutCubic(0.5)).toBe(0.5);
    expect(easeInOutCubic(1)).toBe(1);
    expect(easeInOutCubic(2)).toBe(1);
    expectClose(easeInOutCubic(0.25) + easeInOutCubic(0.75), 1, 'symmetry', 1e-12);
  });

  it('returns no zooms for empty, invalid, or continuously moving samples', () => {
    expect(autoZooms([], 5000)).toEqual([]);
    expect(autoZooms([{ tMs: 100, x: 0.5, y: 0.5, click: true }], 0)).toEqual([]);
    expect(
      autoZooms(
        [
          { tMs: 0, x: 0.1, y: 0.1 },
          { tMs: 500, x: 0.3, y: 0.3 },
          { tMs: 1000, x: 0.5, y: 0.5 },
          { tMs: 1500, x: 0.7, y: 0.7 },
        ],
        2000,
      ),
    ).toEqual([]);
  });

  it('clamps invalid viewport inputs inside the unit square', () => {
    expectViewportInsideUnit(clampViewport(-5, 9, 0.2), 'low-scale');
    expectViewportInsideUnit(clampViewport(Number.NaN, Number.POSITIVE_INFINITY, 3), 'non-finite');
  });

  it('keeps click arrival exact even when duplicate timestamps exist', () => {
    const samples: PointerSample[] = [
      { tMs: 0, x: 0.1, y: 0.1 },
      { tMs: 1000, x: 0.4, y: 0.4, click: false },
      { tMs: 1000, x: 0.42, y: 0.45, click: true },
      { tMs: 2000, x: 0.9, y: 0.9 },
    ];
    expect(smoothPointerAt(1000, samples)).toEqual({ x: 0.42, y: 0.45, click: true });
    expect(smoothPointerAt(0, [])).toEqual({ x: 0.5, y: 0.5, click: false });
  });

  it('keeps an oversized camera inside bounds and picks the farthest corner', () => {
    const slot = cameraAwayFromPointer(0.2, 0.2, 0.9, 0.9, 0.04);
    expect(slot.x).toBeGreaterThanOrEqual(0);
    expect(slot.y).toBeGreaterThanOrEqual(0);
    expect(slot.x + slot.w).toBeLessThanOrEqual(1 + 1e-12);
    expect(slot.y + slot.h).toBeLessThanOrEqual(1 + 1e-12);
    expectClose(slot.x, 0.06, 'oversized x', 1e-9);
    expectClose(slot.y, 0.06, 'oversized y', 1e-9);
  });
});
