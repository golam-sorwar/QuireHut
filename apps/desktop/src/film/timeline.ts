/** Plain sums for the timeline. No UI, no files. */

export type ClipLike = {
  id: string;
  start: number;
  end: number | null;
  duration: number;
};

export function clipEnd(c: ClipLike): number {
  const end = c.end ?? c.duration;
  if (end > 0) return Math.max(c.start, end);
  return c.start;
}

export function clipLength(c: ClipLike): number {
  return Math.max(0, clipEnd(c) - c.start);
}

/** Where each clip starts on the timeline, in order. */
export function clipStarts<T extends ClipLike>(clips: T[]): number[] {
  const out: number[] = [];
  let at = 0;
  for (const c of clips) {
    out.push(at);
    at += clipLength(c);
  }
  return out;
}

export function totalLength<T extends ClipLike>(clips: T[]): number {
  let t = 0;
  for (const c of clips) t += clipLength(c);
  return t;
}

/** The clip at a timeline time, and the offset inside it. */
export function clipAtTime<T extends ClipLike>(clips: T[], time: number): { clip: T; index: number; offset: number } | null {
  let at = 0;
  for (let i = 0; i < clips.length; i++) {
    const c = clips[i]!;
    const len = clipLength(c);
    const next = at + len;
    if (time < next || i === clips.length - 1) {
      return { clip: c, index: i, offset: Math.max(0, Math.min(len, time - at)) };
    }
    at = next;
  }
  return null;
}

export function splitAt<T extends ClipLike>(clip: T, at: number): [T, T] | null {
  const len = clipLength(clip);
  if (at <= 0.05 || at >= len - 0.05) return null;
  const cut = clip.start + at;
  const left = { ...clip, end: cut };
  const right = { ...clip, id: '', start: cut, end: clip.end ?? (clip.duration > 0 ? clip.duration : null) };
  return [left, right];
}

export function trimStart(c: ClipLike, next: number): number {
  const end = clipEnd(c);
  const max = end - 0.05;
  return Math.max(0, Math.min(next, max));
}

export function trimEnd(c: ClipLike, next: number, sourceDuration: number): number {
  const min = c.start + 0.05;
  const limit = sourceDuration > 0 ? sourceDuration : Number.POSITIVE_INFINITY;
  return Math.max(min, Math.min(next, limit));
}

/** Snap a time to the nearest target within radius (in the same unit: seconds). */
export function snapTime(value: number, targets: number[], radius: number): { value: number; snapped: number | null } {
  let best: number | null = null;
  let dist = radius;
  for (const t of targets) {
    const d = Math.abs(t - value);
    if (d < dist) {
      dist = d;
      best = t;
    }
  }
  return best === null ? { value, snapped: null } : { value: best, snapped: best };
}

/** Snap targets for a timeline: clip edges and the playhead. */
export function snapTargets<T extends ClipLike>(clips: T[], playhead: number, skipId?: string): number[] {
  const out: number[] = [playhead];
  let at = 0;
  for (const c of clips) {
    if (c.id !== skipId) out.push(at);
    at += clipLength(c);
    if (c.id !== skipId) out.push(at);
  }
  return out;
}

/** Visible index range for a vertical/linear list. */
export function visibleRange(
  scroll: number,
  size: number,
  itemSize: number,
  count: number,
  overscan = 4,
): { start: number; end: number } {
  if (itemSize <= 0 || count <= 0) return { start: 0, end: count };
  const start = Math.max(0, Math.floor(scroll / itemSize) - overscan);
  const end = Math.min(count, Math.ceil((scroll + size) / itemSize) + overscan);
  return { start, end };
}

export function moveIndex<T>(list: T[], from: number, to: number): T[] {
  if (from < 0 || from >= list.length) return list;
  const next = [...list];
  const [item] = next.splice(from, 1);
  const index = Math.max(0, Math.min(to, next.length));
  next.splice(index, 0, item!);
  return next;
}

export function timeFromPx(px: number, pxPerSecond: number): number {
  if (pxPerSecond <= 0) return 0;
  return Math.max(0, px / pxPerSecond);
}

export function pxFromTime(time: number, pxPerSecond: number): number {
  return Math.max(0, time * pxPerSecond);
}

export type KeyAction =
  | 'play'
  | 'split'
  | 'delete'
  | 'undo'
  | 'redo'
  | 'frame-back'
  | 'frame-forward'
  | 'jog-back'
  | 'jog-forward'
  | 'faster'
  | 'slower'
  | 'next-edge'
  | 'prev-edge'
  | null;

export function keyAction(key: string, ctrl: boolean, meta: boolean, shift: boolean): KeyAction {
  const mod = ctrl || meta;
  if (mod && key.toLowerCase() === 'z') return shift ? 'redo' : 'undo';
  if (mod) return null;
  switch (key) {
    case ' ':
    case 'k':
    case 'K':
      return key === 'k' || key === 'K' ? 'play' : 'play';
    case 'j':
    case 'J':
      return 'jog-back';
    case 'l':
    case 'L':
      return 'jog-forward';
    case 's':
    case 'S':
      return 'split';
    case 'Delete':
    case 'Backspace':
      return 'delete';
    case 'ArrowLeft':
      return shift ? 'prev-edge' : 'frame-back';
    case 'ArrowRight':
      return shift ? 'next-edge' : 'frame-forward';
    default:
      return null;
  }
}
