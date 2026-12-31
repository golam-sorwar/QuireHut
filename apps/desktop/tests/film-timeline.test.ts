import { describe, expect, it } from 'vitest';
import {
  clipAtTime,
  clipStarts,
  moveIndex,
  pxFromTime,
  snapTargets,
  snapTime,
  splitAt,
  timeFromPx,
  totalLength,
  trimEnd,
  trimStart,
  visibleRange,
} from '@/film/timeline';
import {
  commit,
  duplicateClip,
  emptyProject,
  historyOf,
  moveClip,
  redo,
  removeClip,
  splitClip,
  trimClipEnd,
  trimClipStart,
  undo,
  type Clip,
  type FilmProject,
} from '@/film/project';

function clip(id: string, start: number, end: number | null, duration: number, kind: Clip['kind'] = 'video'): Clip {
  return {
    id,
    handle: `h-${id}`,
    name: `${id}.mp4`,
    kind,
    start,
    end,
    duration,
    volume: 1,
    title: '',
    transition: 'none',
    tint: 'none',
  };
}

function project(clips: Clip[]): FilmProject {
  return { ...emptyProject('Test'), clips, selected: clips[0]?.id ?? null };
}

describe('timeline sums', () => {
  it('splits a clip at a point', () => {
    const c = clip('a', 0, 10, 10);
    const parts = splitAt(c, 4);
    expect(parts).not.toBeNull();
    const [left, right] = parts!;
    expect(left.start).toBe(0);
    expect(left.end).toBe(4);
    expect(right.start).toBe(4);
    expect(right.end).toBe(10);
    expect(right.id).toBe('');
  });

  it('refuses a split at the edge', () => {
    const c = clip('a', 0, 10, 10);
    expect(splitAt(c, 0)).toBeNull();
    expect(splitAt(c, 0.01)).toBeNull();
    expect(splitAt(c, 9.99)).toBeNull();
    expect(splitAt(c, 10)).toBeNull();
  });

  it('trims start and end within bounds', () => {
    const c = clip('a', 2, 10, 10);
    expect(trimStart(c, 5)).toBe(5);
    expect(trimStart(c, -1)).toBe(0);
    expect(trimStart(c, 99)).toBe(9.95);
    expect(trimEnd(c, 8, 10)).toBe(8);
    expect(trimEnd(c, 1, 10)).toBe(2.05);
    expect(trimEnd(c, 50, 10)).toBe(10);
  });

  it('moves clips by index and computes positions', () => {
    expect(moveIndex(['a', 'b', 'c'], 0, 2)).toEqual(['b', 'c', 'a']);
    expect(moveIndex(['a', 'b', 'c'], 2, 0)).toEqual(['c', 'a', 'b']);
    const clips = [clip('a', 0, 2, 2), clip('b', 1, 4, 4), clip('c', 0, 5, 5)];
    expect(clipStarts(clips)).toEqual([0, 2, 5]);
    expect(totalLength(clips)).toBe(10);
  });

  it('snaps to clip edges and the playhead', () => {
    const clips = [clip('a', 0, 2, 2), clip('b', 0, 3, 3)];
    const targets = snapTargets(clips, 1.5);
    expect(targets).toContain(0);
    expect(targets).toContain(2);
    expect(targets).toContain(5);
    expect(targets).toContain(1.5);
    expect(snapTime(1.96, targets, 0.1)).toEqual({ value: 2, snapped: 2 });
    expect(snapTime(1.7, targets, 0.1)).toEqual({ value: 1.7, snapped: null });
  });

  it('maps time and pixels', () => {
    expect(timeFromPx(200, 100)).toBe(2);
    expect(pxFromTime(2, 100)).toBe(200);
    expect(timeFromPx(10, 0)).toBe(0);
  });

  it('finds the clip at a time', () => {
    const clips = [clip('a', 0, 2, 2), clip('b', 0, 3, 3)];
    expect(clipAtTime(clips, 0)?.clip.id).toBe('a');
    expect(clipAtTime(clips, 1.5)?.clip.id).toBe('a');
    expect(clipAtTime(clips, 2)?.clip.id).toBe('b');
    expect(clipAtTime(clips, 4)?.offset).toBeCloseTo(2);
  });
});

describe('timeline project actions', () => {
  it('splits and can undo it', () => {
    const p = project([clip('a', 0, 10, 10)]);
    const h = commit(historyOf(p), splitClip(p, 'a', 4));
    expect(h.present.clips).toHaveLength(2);
    expect(h.present.clips[0]!.end).toBe(4);
    expect(h.present.clips[1]!.start).toBe(4);
    expect(h.present.selected).toBe(h.present.clips[1]!.id);
    const back = undo(h);
    expect(back.present.clips).toHaveLength(1);
    expect(back.present.clips[0]!.end).toBe(10);
  });

  it('trims and can undo it', () => {
    const p = project([clip('a', 0, 10, 10)]);
    const h1 = commit(historyOf(p), trimClipStart(p, 'a', 2));
    expect(h1.present.clips[0]!.start).toBe(2);
    const h2 = commit(h1, trimClipEnd(h1.present, 'a', 8));
    expect(h2.present.clips[0]!.end).toBe(8);
    const back = undo(undo(h2));
    expect(back.present.clips[0]!.start).toBe(0);
    expect(back.present.clips[0]!.end).toBe(10);
  });

  it('moves and can undo it', () => {
    const p = project([clip('a', 0, 2, 2), clip('b', 0, 2, 2), clip('c', 0, 2, 2)]);
    const h = commit(historyOf(p), moveClip(p, 'c', 0));
    expect(h.present.clips.map((c) => c.id)).toEqual(['c', 'a', 'b']);
    expect(undo(h).present.clips.map((c) => c.id)).toEqual(['a', 'b', 'c']);
    expect(redo(h).present.clips.map((c) => c.id)).toEqual(['c', 'a', 'b']);
  });

  it('deletes, closes the gap, and can undo it', () => {
    const p = project([clip('a', 0, 2, 2), clip('b', 0, 3, 3), clip('c', 0, 4, 4)]);
    const h = commit(historyOf(p), removeClip(p, 'b'));
    expect(h.present.clips.map((c) => c.id)).toEqual(['a', 'c']);
    expect(totalLength(h.present.clips)).toBe(6);
    const back = undo(h);
    expect(back.present.clips.map((c) => c.id)).toEqual(['a', 'b', 'c']);
  });

  it('duplicates and can undo it', () => {
    const p = project([clip('a', 0, 2, 2)]);
    const h = commit(historyOf(p), duplicateClip(p, 'a'));
    expect(h.present.clips).toHaveLength(2);
    expect(h.present.clips[1]!.start).toBe(0);
    expect(h.present.clips[1]!.end).toBe(2);
    expect(h.present.clips[1]!.id).not.toBe('a');
    expect(undo(h).present.clips).toHaveLength(1);
  });

  it('handles 200 clips without breaking order or totals', () => {
    const clips = Array.from({ length: 200 }, (_, i) => clip(`c${i}`, 0, 1, 1));
    const p = project(clips);
    expect(totalLength(p.clips)).toBe(200);
    expect(clipStarts(p.clips)[199]).toBe(199);
    const moved = moveClip(p, 'c199', 0);
    expect(moved.clips[0]!.id).toBe('c199');
    expect(moved.clips).toHaveLength(200);
    expect(totalLength(moved.clips)).toBe(200);
    const range = visibleRange(500, 300, 48, 200);
    expect(range.start).toBeGreaterThanOrEqual(0);
    expect(range.end).toBeLessThanOrEqual(200);
    expect(range.end).toBeGreaterThan(range.start);
    // only the visible slice would be drawn
    expect(range.end - range.start).toBeLessThan(30);
  });
});

import { keyAction } from '@/film/timeline';

describe('timeline keyboard', () => {
  it('maps the editor keys', () => {
    expect(keyAction(' ', false, false, false)).toBe('play');
    expect(keyAction('j', false, false, false)).toBe('jog-back');
    expect(keyAction('k', false, false, false)).toBe('play');
    expect(keyAction('l', false, false, false)).toBe('jog-forward');
    expect(keyAction('s', false, false, false)).toBe('split');
    expect(keyAction('S', false, false, false)).toBe('split');
    expect(keyAction('Delete', false, false, false)).toBe('delete');
    expect(keyAction('Backspace', false, false, false)).toBe('delete');
    expect(keyAction('ArrowLeft', false, false, false)).toBe('frame-back');
    expect(keyAction('ArrowRight', false, false, false)).toBe('frame-forward');
    expect(keyAction('z', true, false, false)).toBe('undo');
    expect(keyAction('z', false, true, false)).toBe('undo');
    expect(keyAction('z', true, false, true)).toBe('redo');
    expect(keyAction('z', false, true, true)).toBe('redo');
  });

  it('ignores other keys and modified letters', () => {
    expect(keyAction('a', false, false, false)).toBeNull();
    expect(keyAction('s', true, false, false)).toBeNull();
    expect(keyAction('Delete', true, false, false)).toBeNull();
  });
});
