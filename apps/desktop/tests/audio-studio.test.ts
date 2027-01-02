import { describe, expect, it } from 'vitest';
import { start } from '@/lib/tools';
import { mediaTool } from '@/lib/media';
import { treatment, treatments } from '@/lib/audioStudio';
import { boundary, columns, merged, peakIndex, quietParts, timeAt, viewport, type Interval } from '@/lib/clipTimeline';

describe('Sound settings', () => {
  it('switches from manual gain to a speech target as one edit without changing the selection, output or fades', () => {
    const tool = mediaTool(false);
    if (tool.view !== 'form') throw new Error('Expected audio fields');
    const before = { ...start(tool.fields), start: 5, gainDb: 3, limitPeaks: true, fadeIn: 0.1, format: 'flac' };
    const after = treatment(before, treatments[0]);
    expect(before.gainDb).toBe(3);
    const step = tool.build(after, []).steps[0];
    expect(step).toMatchObject({
      op: 'media',
      format: 'flac',
      settings: { normalize: true, denoise: true, noiseReduction: 12, loudness: -16, fadeIn: 0.1, start: 5 },
    });
    if (step?.op !== 'media') throw new Error('Expected a media edit');
    expect(step.settings).not.toHaveProperty('gainDb');
    expect(step.settings).not.toHaveProperty('limitPeaks');
    expect(treatment(after)).toMatchObject({ normalize: false, denoise: false, fadeIn: 0.1, start: 5, format: 'flac' });
  });
});

describe('Clip timeline', () => {
  it('zooms inside the source and keeps milliseconds through selection and display', () => {
    expect(viewport(6, 0, 3)).toEqual([0, 3]);
    expect(viewport(6, 6, 3)).toEqual([3, 6]);
    expect(viewport(6, 2, 12)).toEqual([0, 6]);
    expect(timeAt(250, 500, [10.125, 11.125])).toBe(10.625);
    expect(timeAt(-1, 500, [10, 20])).toBe(10);
    expect(timeAt(600, 500, [10, 20])).toBe(20);
    expect([59.999, 60, 61.001, 3600.019].map(boundary)).toEqual(['0:59.999', '1:00.00', '1:01.001', '1:00:00.019']);
  });
  it('skips overlapping cuts once and leaves independent undo boundaries intact', () => {
    const original: Interval[] = [
      [1, 2],
      [4, 5],
      [0, 1.5],
      [1.8, 2.1],
    ];
    expect(merged(original)).toEqual([
      [0, 2.1],
      [4, 5],
    ]);
    expect(original[2]).toEqual([0, 1.5]);
  });
  it('indexes a bounded mono envelope once, keeping the final peak and rendering just the visible region', () => {
    const wave = Array.from({ length: 4000 }, (_, i) => (i === 3999 ? 97 : i === 3 ? 15 : 0));
    const index = peakIndex(wave);
    expect(index.reduce((size, row) => size + row.byteLength, 0)).toBeLessThan(8192);
    expect([...columns(index, [0, 100], 100, 2)]).toEqual([15, 97]);
    expect([...columns(index, [99.9, 100], 100, 4)]).toEqual([0, 0, 0, 97]);
    expect([...columns(peakIndex([0, 0, 2]), [0, 3], 3, 1)]).toEqual([2]);
  });
  it('only suggests gaps that still have room after both margins are kept', () => {
    const wave = [52, 0, 1, 1, 0, 78, 0, 0, 0, 0];
    expect(quietParts(wave, 1, 0.3, 0.1, 0.05)).toEqual([
      [0.2, 0.45],
      [0.7, 0.95],
    ]);
    expect(quietParts(wave, 1, 0.3, 0.2, 0.2)).toEqual([]);
    expect(quietParts([], 1, 0.3, 0, 0)).toEqual([]);
  });
});

describe('Five second comparison', () => {
  it('uses the original speed, cuts and timing, leaving processing for the result only', async () => {
    const { referenceSettings } = await import('@/lib/audioStudio');
    const timing = { start: 5, duration: 10, cuts: [[6, 8]], speed: 0.9 };
    const source = { ...timing, silences: [[9, 10]], gainDb: 5, normalize: true, denoise: true, picture: true, title: 'Example' };
    expect(referenceSettings(source, 5.3)).toEqual({ ...timing, preview: 5, previewAt: 5.3, stripMetadata: true, bits: 16 });
    expect(source.gainDb).toBe(5);
  });
  it('attenuates the louder excerpt, and never derives gain from silence or invalid readings', async () => {
    const { decibels, matchLevels, sampleLevels } = await import('@/lib/audioStudio');
    expect(matchLevels(0.5, 0.25)).toEqual([0.5, 1]);
    expect(matchLevels(0.1, 0.5)).toEqual([1, 0.2]);
    expect(matchLevels(0, 0.2)).toBeNull();
    expect(decibels(0.5)).toBe('-6.0 dBFS');
    expect(decibels(1)).toBe('0.0 dBFS');
    expect(decibels(0)).toBe('Silent');
    for (const blocks of [[Infinity], [], [NaN], ['0'], [1.01], new Array(101).fill(0.1)]) {
      expect(sampleLevels({ blocks, rms: 0.1 })).toBeNull();
    }
    expect(sampleLevels({ blocks: [0, 1], rms: 0.4 })).toEqual({ blocks: [0, 1], rms: 0.4 });
  });
});
