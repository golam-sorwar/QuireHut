import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ref } from 'vue';
import type { FilePlaces } from '@/bindings/FilePlaces';
import { createLastPlaceTracker, loadLastPlace, saveLastPlace } from '@/editor/lastPlace';

const calls: Array<{ command: string; payload: unknown }> = [];
let stored: FilePlaces = { id: 'doc-1', status: 'found', places: [], lastPage: null };

vi.mock('@/lib/bridge', () => ({
  call: vi.fn(async (command: string, payload: unknown) => {
    calls.push({ command, payload });
    if (command === 'filePlaces') return { ...stored };
    if (command === 'setLastPlace') {
      stored = { ...stored, lastPage: (payload as { page?: number }).page ?? null };
      return null;
    }
    return null;
  }),
}));

describe('continue reading last place (ED-3)', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    calls.length = 0;
    stored = { id: 'doc-1', status: 'found', places: [], lastPage: null };
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('does not jump or start a notice timer if the document closed during restore', async () => {
    stored.lastPage = 6;
    const jumpTo = vi.fn();
    const tracker = createLastPlaceTracker({
      handle: () => 'file-1',
      pageCount: () => 12,
      currentPage: () => 0,
      keepRecents: () => true,
      jumpTo,
    });
    const restore = tracker.restore();
    tracker.dispose();
    await restore;
    expect(jumpTo).not.toHaveBeenCalled();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('reopens where the reader stopped, shows Back to page 1, and jumps back on click', async () => {
    stored = { id: 'doc-1', status: 'found', places: [], lastPage: 6 };
    const current = ref(0);
    const keepRecents = ref(true);
    const jumps: number[] = [];

    const tracker = createLastPlaceTracker({
      handle: () => 'file-1',
      pageCount: () => 12,
      currentPage: () => current.value,
      keepRecents: () => keepRecents.value,
      jumpTo: (page) => {
        jumps.push(page);
        current.value = page;
      },
      delayMs: 200,
      noticeMs: 5000,
    });

    await tracker.restore();
    expect(jumps).toEqual([6]);
    expect(tracker.resumed.value).toBe(6);

    // Moving to a new page saves after the debounce.
    current.value = 8;
    tracker.record(8);
    await vi.advanceTimersByTimeAsync(250);
    expect(stored.lastPage).toBe(8);

    // Clicking "Back to page 1" jumps to page 0 and clears the saved page.
    await tracker.backToFirst();
    expect(jumps).toEqual([6, 0]);
    expect(tracker.resumed.value).toBeNull();
    expect(stored.lastPage).toBeNull();

    tracker.dispose();
  });

  it('hides the Back to page 1 prompt automatically after a moment', async () => {
    stored = { id: 'doc-1', status: 'found', places: [], lastPage: 4 };
    const tracker = createLastPlaceTracker({
      handle: () => 'file-1',
      pageCount: () => 10,
      currentPage: () => 0,
      keepRecents: () => true,
      jumpTo: () => {},
      noticeMs: 4000,
    });

    await tracker.restore();
    expect(tracker.resumed.value).toBe(4);

    await vi.advanceTimersByTimeAsync(4100);
    expect(tracker.resumed.value).toBeNull();
    tracker.dispose();
  });

  it('stores nothing and loads nothing when Recent files is turned off', async () => {
    stored = { id: 'doc-1', status: 'found', places: [], lastPage: 5 };
    const jumps: number[] = [];
    const tracker = createLastPlaceTracker({
      handle: () => 'file-1',
      pageCount: () => 10,
      currentPage: () => 7,
      keepRecents: () => false,
      jumpTo: (page) => jumps.push(page),
      delayMs: 100,
    });

    await tracker.restore();
    tracker.record(7);
    await vi.advanceTimersByTimeAsync(300);
    await tracker.flush();
    tracker.dispose();

    expect(jumps).toEqual([]);
    expect(tracker.resumed.value).toBeNull();
    expect(calls).toEqual([]);
    expect(await loadLastPlace('file-1', 10, false)).toBeNull();
    await saveLastPlace('file-1', 7, false);
    expect(calls).toEqual([]);
  });

  it('ignores out-of-range saved pages and persists on flush after a restart', async () => {
    stored = { id: 'doc-1', status: 'found', places: [], lastPage: 40 };
    expect(await loadLastPlace('file-1', 10, true)).toBeNull();

    stored = { id: 'doc-1', status: 'found', places: [], lastPage: null };
    const current = ref(0);
    const first = createLastPlaceTracker({
      handle: () => 'file-1',
      pageCount: () => 10,
      currentPage: () => current.value,
      keepRecents: () => true,
      jumpTo: () => {},
      delayMs: 500,
    });
    await first.restore();
    current.value = 3;
    first.record(3);
    // Closing before debounce fires still flushes the place.
    await first.flush();
    first.dispose();
    expect(stored.lastPage).toBe(3);

    // Reopening after a restart lands back on page 3.
    const jumps: number[] = [];
    const reopened = createLastPlaceTracker({
      handle: () => 'file-1',
      pageCount: () => 10,
      currentPage: () => 0,
      keepRecents: () => true,
      jumpTo: (page) => jumps.push(page),
    });
    await reopened.restore();
    expect(jumps).toEqual([3]);
    expect(reopened.resumed.value).toBe(3);
    reopened.dispose();
  });
});
