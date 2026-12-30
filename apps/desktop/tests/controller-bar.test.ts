import { describe, expect, it } from 'vitest';
import {
  barCloseEndsRecording,
  clampBarToMonitors,
  confirmBarAction,
  loadBarPosition,
  saveBarPosition,
  visibleBarActions,
  type BarCapabilities,
  type BarPhase,
  type BarStorage,
  type MonitorRect,
} from '@/capture/controller/bar';

function memoryStorage(): BarStorage {
  const data = new Map<string, string>();
  return {
    getItem(key) {
      return data.has(key) ? (data.get(key) ?? null) : null;
    },
    setItem(key, value) {
      data.set(key, value);
    },
  };
}

const primary: MonitorRect = { id: 'main', x: 0, y: 0, width: 1920, height: 1080 };
const right: MonitorRect = { id: 'right', x: 1920, y: 0, width: 1440, height: 900 };
const left: MonitorRect = { id: 'left', x: -1280, y: 100, width: 1280, height: 800 };
const barSize = { width: 320, height: 48 };

const allCapabilities: BarCapabilities = {
  muted: false,
  camera: true,
  draw: true,
  bookmark: true,
  restart: true,
};

describe('clampBarToMonitors', () => {
  it('keeps positions already inside a monitor unchanged', () => {
    expect(clampBarToMonitors({ x: 400, y: 600 }, barSize, [primary, right])).toEqual({ x: 400, y: 600 });
    expect(clampBarToMonitors({ x: 2100, y: 300 }, barSize, [primary, right])).toEqual({ x: 2100, y: 300 });
    expect(clampBarToMonitors({ x: -1000, y: 400 }, barSize, [left, primary])).toEqual({ x: -1000, y: 400 });
  });

  it('clamps positions outside every monitor edge with the requested margin', () => {
    expect(clampBarToMonitors({ x: -200, y: -50 }, barSize, [primary])).toEqual({ x: 12, y: 12 });
    expect(clampBarToMonitors({ x: 2500, y: 1400 }, barSize, [primary])).toEqual({
      x: 1920 - 320 - 12,
      y: 1080 - 48 - 12,
    });
    expect(clampBarToMonitors({ x: -1800, y: 1200 }, barSize, [left, primary], 20)).toEqual({
      x: -1280 + 20,
      y: 100 + 800 - 48 - 20,
    });
  });

  it('keeps the bar on the nearest monitor when outside all screens', () => {
    expect(clampBarToMonitors({ x: 4000, y: 1500 }, barSize, [primary, right])).toEqual({
      x: 1920 + 1440 - 320 - 12,
      y: 900 - 48 - 12,
    });
    expect(clampBarToMonitors({ x: -2200, y: 50 }, barSize, [primary, left])).toEqual({
      x: -1280 + 12,
      y: 100 + 12,
    });
  });

  it('snaps cleanly onto the first remaining monitor when a secondary monitor disappears', () => {
    const savedOnRight = { x: 2600, y: 820 };
    expect(clampBarToMonitors(savedOnRight, barSize, [primary])).toEqual({
      x: 1920 - 320 - 12,
      y: 820,
    });

    const savedOnLeft = { x: -900, y: 500 };
    expect(clampBarToMonitors(savedOnLeft, barSize, [primary])).toEqual({
      x: 12,
      y: 500,
    });
  });

  it('snaps non-finite points cleanly onto the first remaining monitor', () => {
    expect(clampBarToMonitors({ x: Number.NaN, y: 200 }, barSize, [primary, right])).toEqual({ x: 12, y: 12 });
    expect(clampBarToMonitors({ x: 200, y: Number.POSITIVE_INFINITY }, barSize, [right, primary])).toEqual({
      x: 1920 + 12,
      y: 12,
    });
  });

  it('handles monitors smaller than the bar plus margin without returning inverted coordinates', () => {
    const tiny: MonitorRect = { id: 'tiny', x: 10, y: 20, width: 330, height: 60 };
    expect(clampBarToMonitors({ x: 0, y: 0 }, barSize, [tiny], 12)).toEqual({ x: 15, y: 26 });

    const narrower: MonitorRect = { id: 'narrow', x: 10, y: 20, width: 200, height: 30 };
    expect(clampBarToMonitors({ x: 50, y: 50 }, barSize, [narrower], 12)).toEqual({ x: 10, y: 20 });
  });

  it('returns a finite fallback when no valid monitors are provided', () => {
    expect(clampBarToMonitors({ x: 120, y: 240 }, barSize, [])).toEqual({ x: 120, y: 240 });
    expect(clampBarToMonitors({ x: Number.NaN, y: 240 }, barSize, [])).toEqual({ x: 0, y: 240 });
  });
});

describe('saveBarPosition and loadBarPosition', () => {
  it('remembers positions independently per monitor', () => {
    const storage = memoryStorage();
    expect(saveBarPosition(storage, 'main', { x: 100, y: 900 })).toBe(true);
    expect(saveBarPosition(storage, 'right', { x: 2200, y: 720 })).toBe(true);

    expect(loadBarPosition(storage, 'main')).toEqual({ x: 100, y: 900 });
    expect(loadBarPosition(storage, 'right')).toEqual({ x: 2200, y: 720 });
    expect(loadBarPosition(storage, 'missing')).toBeNull();
  });

  it('rejects corrupt, incomplete, or non-finite stored values', () => {
    const storage = memoryStorage();
    storage.setItem('quirehut.capture.bar.position.bad-json', '{not json');
    storage.setItem('quirehut.capture.bar.position.bad-shape', JSON.stringify({ x: '10', y: 20 }));
    storage.setItem('quirehut.capture.bar.position.null', 'null');
    storage.setItem('quirehut.capture.bar.position.empty', '');

    expect(loadBarPosition(storage, 'bad-json')).toBeNull();
    expect(loadBarPosition(storage, 'bad-shape')).toBeNull();
    expect(loadBarPosition(storage, 'null')).toBeNull();
    expect(loadBarPosition(storage, 'empty')).toBeNull();
    expect(saveBarPosition(storage, 'main', { x: Number.NaN, y: 10 })).toBe(false);
    expect(saveBarPosition(storage, '', { x: 10, y: 20 })).toBe(false);
  });

  it('swallows storage access errors safely', () => {
    const broken: BarStorage = {
      getItem() {
        throw new Error('blocked');
      },
      setItem() {
        throw new Error('quota');
      },
    };

    expect(saveBarPosition(broken, 'main', { x: 10, y: 20 })).toBe(false);
    expect(loadBarPosition(broken, 'main')).toBeNull();
    expect(saveBarPosition(undefined, 'main', { x: 10, y: 20 })).toBe(false);
    expect(loadBarPosition(null, 'main')).toBeNull();
  });
});

describe('visibleBarActions', () => {
  it('shows the right controls for every session phase', () => {
    const byPhase: Record<BarPhase, string[]> = {
      idle: ['close'],
      countdown: ['discard', 'close'],
      recording: ['pause', 'mute', 'camera', 'draw', 'bookmark', 'restart', 'stop', 'discard', 'close'],
      paused: ['resume', 'mute', 'camera', 'draw', 'bookmark', 'restart', 'stop', 'discard', 'close'],
      done: ['close'],
    };

    for (const [phase, expected] of Object.entries(byPhase) as [BarPhase, string[]][]) {
      expect(visibleBarActions(phase, allCapabilities)).toEqual(expected);
    }
  });

  it('switches mute to unmute when muted and hides unavailable capabilities', () => {
    expect(
      visibleBarActions('recording', {
        muted: true,
        camera: false,
        draw: false,
        bookmark: false,
        restart: false,
      }),
    ).toEqual(['pause', 'unmute', 'stop', 'discard', 'close']);

    expect(
      visibleBarActions('paused', {
        muted: true,
        camera: true,
        draw: false,
        bookmark: true,
        restart: false,
      }),
    ).toEqual(['resume', 'unmute', 'camera', 'bookmark', 'stop', 'discard', 'close']);
  });

  it('guarantees closing the bar never ends a recording', () => {
    expect(barCloseEndsRecording).toBe(false);
    expect(visibleBarActions('recording', allCapabilities)).toContain('close');
    expect(visibleBarActions('paused', allCapabilities)).toContain('close');
  });
});

describe('confirmBarAction', () => {
  it('requires one inline confirmation before discarding', () => {
    const first = confirmBarAction(null, 'discard');
    expect(first).toEqual({ nextConfirm: 'discard', proceed: false });

    const second = confirmBarAction(first.nextConfirm, 'discard');
    expect(second).toEqual({ nextConfirm: null, proceed: true });
  });

  it('requires one inline confirmation before restarting', () => {
    const first = confirmBarAction(null, 'restart');
    expect(first).toEqual({ nextConfirm: 'restart', proceed: false });

    const second = confirmBarAction(first.nextConfirm, 'restart');
    expect(second).toEqual({ nextConfirm: null, proceed: true });
  });

  it('resets confirmation instead of proceeding when switching between discard and restart', () => {
    expect(confirmBarAction('discard', 'restart')).toEqual({ nextConfirm: 'restart', proceed: false });
    expect(confirmBarAction('restart', 'discard')).toEqual({ nextConfirm: 'discard', proceed: false });
  });
});
