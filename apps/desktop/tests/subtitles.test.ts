import { describe, expect, it } from 'vitest';
import {
  findReplace,
  joinCues,
  makeCue,
  moveCue,
  normalizeCues,
  overlaps,
  parseCaptions,
  splitCue,
  toSrt,
  toVtt,
} from '@/lib/subtitles';

describe('subtitles', () => {
  it('saving and reading again gives the same', () => {
    const cues = [makeCue(1, 2.5, 'Hello world'), makeCue(4, 5, 'Second line\nwith two lines'), makeCue(65.25, 66, 'Last')];
    const srt = toSrt(cues);
    const read = parseCaptions(srt);
    expect(read.map((c) => ({ start: c.start, end: c.end, text: c.text }))).toEqual(
      cues.map((c) => ({ start: c.start, end: c.end, text: c.text })),
    );

    const vtt = toVtt(cues);
    const readVtt = parseCaptions(vtt);
    expect(readVtt.map((c) => ({ start: c.start, end: c.end, text: c.text }))).toEqual(
      cues.map((c) => ({ start: c.start, end: c.end, text: c.text })),
    );
  });

  it('joined scripts are read', () => {
    const a = toSrt([makeCue(1, 2, 'One')]);
    const b = toSrt([makeCue(3, 4, 'Two')]);
    const read = parseCaptions(`${a}\n${b}`);
    expect(read).toHaveLength(2);
    expect(read[0]?.text).toBe('One');
    expect(read[1]?.text).toBe('Two');
  });

  it('times never overlap after normalizing', () => {
    const cues = [makeCue(2, 3, 'B'), makeCue(1, 2.5, 'A overlaps'), makeCue(2.4, 2.6, 'C tiny')];
    const clean = normalizeCues(cues);
    expect(overlaps(clean)).toBe(false);
    expect(clean[0]?.start).toBeLessThanOrEqual(clean[0]!.end);
    for (let i = 1; i < clean.length; i++) {
      expect(clean[i]!.start).toBeGreaterThanOrEqual(clean[i - 1]!.end - 0.001);
    }
  });

  it('2000 subtitles stay quick', () => {
    const cues = Array.from({ length: 2000 }, (_, i) => makeCue(i * 2, i * 2 + 1, `Line ${i}`));
    const start = performance.now();
    const srt = toSrt(cues);
    const read = parseCaptions(srt);
    const clean = normalizeCues(read);
    const replaced = findReplace(clean, 'Line', 'Row');
    const moved = replaced.cues.map((c) => moveCue(c, 0.5));
    const split = splitCue(moved[100]!);
    const joined = joinCues(moved[200]!, moved[201]!);
    const ms = performance.now() - start;
    expect(read).toHaveLength(2000);
    expect(replaced.count).toBe(2000);
    expect(moved[0]?.start).toBeCloseTo(0.5, 2);
    expect(split).not.toBeNull();
    expect(joined.text).toContain('Row 200');
    expect(ms).toBeLessThan(1000);
  });

  it('split and join keep text', () => {
    const cue = makeCue(10, 12, 'Hello world');
    const parts = splitCue(cue);
    expect(parts).not.toBeNull();
    expect(parts![0].text).toBe('Hello');
    expect(parts![1].text).toBe('world');
    expect(parts![0].end).toBe(parts![1].start);
    const joined = joinCues(parts![0], parts![1]);
    expect(joined.text).toBe('Hello\nworld');
    expect(joined.start).toBe(10);
    expect(joined.end).toBe(12);
  });
});
