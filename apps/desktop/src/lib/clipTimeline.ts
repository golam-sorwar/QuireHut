import { writeTime } from './media';

export type Interval = [number, number];
export const millis = (t: number) => Math.round(t * 1000) / 1000;
export const clamp = (t: number, min: number, max: number) => Math.max(min, Math.min(t, max));

/** Keep the usual two decimal places unless that would move an edit. */
export function boundary(t: number): string {
  const ms = Math.max(0, Math.round(t * 1000));
  return writeTime(Math.floor(ms / 10) / 100) + (ms % 10 || '');
}

export function viewport(duration: number, center: number, width: number): Interval {
  const span = clamp(width, Math.min(0.1, duration), duration);
  const from = clamp(center - span / 2, 0, duration - span);
  return [from, from + span];
}

export function timeAt(offset: number, width: number, [a, b]: Interval) {
  const ratio = clamp(offset / (width || 1), 0, 1);
  return clamp(millis(a + (b - a) * ratio), a, b);
}

/** Merge overlapping ranges once when the edit changes, never in the playback loop. */
export function merged(intervals: Interval[]): Interval[] {
  const out: Interval[] = [];
  for (const [a, b] of [...intervals].sort((x, y) => x[0] - y[0])) {
    const last = out.at(-1);
    if (last && last[1] >= a) last[1] = Math.max(last[1], b);
    else out.push([a, b]);
  }
  return out;
}

/** Largest absolute peak in progressively wider blocks. The sum is below twice the largest power of two. */
export function peakIndex(wave: number[]) {
  const levels = [Uint8Array.from(wave)];
  while (levels.at(-1)!.length > 1) {
    const row = levels.at(-1)!;
    const next = new Uint8Array(Math.ceil(row.length / 2));
    for (let i = 0; i < next.length; i++) next[i] = Math.max(row[i * 2]!, row[i * 2 + 1] ?? 0);
    levels.push(next);
  }
  return levels;
}

/** Aggregate only visible columns, preserving short peaks when zoomed out. */
export function columns(levels: Uint8Array[], [from, to]: Interval, duration: number, width: number) {
  const out = new Uint8Array(width);
  const length = levels[0]?.length ?? 0;
  if (!length || !duration || !width) return out;
  const step = (length * (to - from)) / duration / width;
  const start = (from / duration) * length;
  // Suppress floating-point dust at exact block boundaries (e.g. 99.9 s of a 100 s track).
  const edge = (i: number) => Math.round((start + i * step) * 1e9) / 1e9;
  for (let i = 0; i < width; i++) {
    let a = clamp(Math.floor(edge(i)), 0, length - 1);
    let b = clamp(Math.ceil(edge(i + 1)), a + 1, length);
    let peak = 0;
    // Use larger blocks only when fully inside this column. A neighbouring transient
    // must not leak into the selection when a zoomed window starts mid-block.
    for (let level = 0; a < b; level++) {
      const row = levels[level]!;
      if (a % 2) peak = Math.max(peak, row[a++]!);
      if (b % 2) peak = Math.max(peak, row[--b]!);
      a /= 2;
      b /= 2;
    }
    out[i] = peak;
  }
  return out;
}

/** Regions of near silence for review only. The input is a downsampled mono overview, not the output. */
export function quietParts(wave: number[], duration: number, gap: number, before: number, after: number): Interval[] {
  const step = duration / wave.length;
  if (!(step > 0) || !Number.isFinite(step)) return [];
  const out: Interval[] = [];
  let start = 0;
  for (let i = 0; i <= wave.length; i++) {
    if (i < wave.length && wave[i]! <= 1) continue;
    const a = millis(start * step + before);
    const b = millis(i * step - after);
    if (b > a && (i - start) * step >= gap) out.push([a, b]);
    start = i + 1;
  }
  return out;
}
