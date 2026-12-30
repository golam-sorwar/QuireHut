import { describe, expect, it } from 'vitest';
import {
  MAX_RECENT_COLOURS,
  formatColour,
  formatQrResult,
  measureRuler,
  previewTextSnippet,
  pushRecentColour,
  rgbToHex,
  rgbToHsl,
  sampleEdgeColour,
} from '@/capture/overlay/tools';

describe('colour formatting', () => {
  it('converts reference colours to uppercase hex, rgb and hsl', () => {
    const cases: Array<{
      rgb: [number, number, number];
      hex: string;
      rgbText: string;
      hsl: { h: number; s: number; l: number };
      hslText: string;
    }> = [
      { rgb: [0, 0, 0], hex: '#000000', rgbText: 'rgb(0, 0, 0)', hsl: { h: 0, s: 0, l: 0 }, hslText: 'hsl(0, 0%, 0%)' },
      {
        rgb: [255, 255, 255],
        hex: '#FFFFFF',
        rgbText: 'rgb(255, 255, 255)',
        hsl: { h: 0, s: 0, l: 100 },
        hslText: 'hsl(0, 0%, 100%)',
      },
      { rgb: [255, 0, 0], hex: '#FF0000', rgbText: 'rgb(255, 0, 0)', hsl: { h: 0, s: 100, l: 50 }, hslText: 'hsl(0, 100%, 50%)' },
      {
        rgb: [0, 255, 0],
        hex: '#00FF00',
        rgbText: 'rgb(0, 255, 0)',
        hsl: { h: 120, s: 100, l: 50 },
        hslText: 'hsl(120, 100%, 50%)',
      },
      {
        rgb: [0, 0, 255],
        hex: '#0000FF',
        rgbText: 'rgb(0, 0, 255)',
        hsl: { h: 240, s: 100, l: 50 },
        hslText: 'hsl(240, 100%, 50%)',
      },
      {
        rgb: [128, 128, 128],
        hex: '#808080',
        rgbText: 'rgb(128, 128, 128)',
        hsl: { h: 0, s: 0, l: 50 },
        hslText: 'hsl(0, 0%, 50%)',
      },
    ];

    for (const entry of cases) {
      const [r, g, b] = entry.rgb;
      expect(rgbToHex(r, g, b)).toBe(entry.hex);
      expect(rgbToHsl(r, g, b)).toEqual(entry.hsl);
      expect(formatColour(entry.rgb, 'hex')).toBe(entry.hex);
      expect(formatColour(entry.rgb, 'rgb')).toBe(entry.rgbText);
      expect(formatColour(entry.rgb, 'hsl')).toBe(entry.hslText);
    }
  });

  it('clamps out-of-range and non-finite colour channels', () => {
    expect(rgbToHex(-10, 300, Number.NaN)).toBe('#00FF00');
    expect(formatColour([-5, 127.6, 999], 'rgb')).toBe('rgb(0, 128, 255)');
    expect(rgbToHsl(255, 0, 0).h).toBe(0);
    expect(rgbToHsl(255, 0, 1).h).toBe(0);
  });
});

describe('edge-clamped colour sampling', () => {
  const rgba = new Uint8ClampedArray([10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255]);

  it('reads inside pixels and clamps edges and out-of-bounds coordinates', () => {
    expect(sampleEdgeColour(rgba, 2, 2, 0, 0)).toEqual([10, 20, 30]);
    expect(sampleEdgeColour(rgba, 2, 2, 1, 0)).toEqual([40, 50, 60]);
    expect(sampleEdgeColour(rgba, 2, 2, 0, 1)).toEqual([70, 80, 90]);
    expect(sampleEdgeColour(rgba, 2, 2, 1, 1)).toEqual([100, 110, 120]);

    expect(sampleEdgeColour(rgba, 2, 2, -5, -10)).toEqual([10, 20, 30]);
    expect(sampleEdgeColour(rgba, 2, 2, 99, -1)).toEqual([40, 50, 60]);
    expect(sampleEdgeColour(rgba, 2, 2, -1, 99)).toEqual([70, 80, 90]);
    expect(sampleEdgeColour(rgba, 2, 2, 99, 99)).toEqual([100, 110, 120]);
    expect(sampleEdgeColour(new Uint8Array(rgba), 2, 2, Number.NaN, 1)).toEqual([70, 80, 90]);
  });

  it('returns black safely for empty or short buffers', () => {
    expect(sampleEdgeColour(new Uint8Array(), 0, 0, 0, 0)).toEqual([0, 0, 0]);
    expect(sampleEdgeColour(new Uint8Array([1, 2, 3]), 2, 2, 1, 1)).toEqual([0, 0, 0]);
  });
});

describe('recent colour history', () => {
  it('deduplicates case-insensitively, moves newest to front and caps at 10', () => {
    expect(MAX_RECENT_COLOURS).toBe(10);

    let list: string[] = [];
    for (let i = 0; i < 12; i += 1) {
      const hex = `#00000${i.toString(16)}`;
      list = pushRecentColour(list, hex);
    }

    expect(list).toHaveLength(10);
    expect(list[0]).toBe('#00000B');
    expect(list[9]).toBe('#000002');

    const moved = pushRecentColour(['#112233', '#aabbcc', '#AABBCC', '#445566'], '#aaBbCc');
    expect(moved).toEqual(['#AABBCC', '#112233', '#445566']);
  });

  it('respects custom max values and ignores blank additions', () => {
    expect(pushRecentColour(['#111111', '#222222', '#333333'], '#444444', 2)).toEqual(['#444444', '#111111']);
    expect(pushRecentColour(['#111111'], '   ')).toEqual(['#111111']);
    expect(pushRecentColour(['#111111'], '#222222', 0)).toEqual([]);
  });
});

describe('ruler measurement', () => {
  it('measures real physical pixel distances at scales 1, 1.5 and 2', () => {
    expect(measureRuler(0, 0, 3, 4, 1)).toEqual({
      dx: 3,
      dy: 4,
      length: 5,
      label: '5 px (3 × 4)',
    });
    expect(measureRuler(0, 0, 3, 4, 1.5)).toEqual({
      dx: 4.5,
      dy: 6,
      length: 7.5,
      label: '7.5 px (4.5 × 6)',
    });
    expect(measureRuler(0, 0, 3, 4, 2)).toEqual({
      dx: 6,
      dy: 8,
      length: 10,
      label: '10 px (6 × 8)',
    });
  });

  it('keeps signed deltas for reverse drags and formats straight lines concisely', () => {
    expect(measureRuler(20, 10, 10, 10, 1.5)).toEqual({
      dx: -15,
      dy: 0,
      length: 15,
      label: '15 px',
    });
    expect(measureRuler(5, 5, 5, 5, 2)).toEqual({
      dx: 0,
      dy: 0,
      length: 0,
      label: '0 px',
    });
  });
});

describe('text snippet preview', () => {
  it('collapses whitespace, trims edges and appends an ellipsis when truncated', () => {
    expect(previewTextSnippet('   Hello\n\t  world   ')).toBe('Hello world');
    expect(previewTextSnippet('one two three four five', 15)).toBe('one two three…');
    expect(previewTextSnippet('abcdefghij', 6)).toBe('abcde…');
    expect(previewTextSnippet('   ')).toBe('');
    expect(previewTextSnippet('hello', 0)).toBe('');
  });

  it('keeps strings that fit within maxLen unchanged', () => {
    const line = 'Exact length text';
    expect(previewTextSnippet(line, line.length)).toBe(line);
  });
});

describe('QR result formatting', () => {
  it('never auto-opens links and warns for URLs and schemes', () => {
    const links = [
      'https://example.com/path',
      '  HTTP://EXAMPLE.COM  ',
      'mailto:hello@example.com',
      'tel:+15550100',
      'javascript:alert(1)',
      'data:text/html,<h1>x</h1>',
      'custom-app://open',
      'www.example.com/docs',
      'ht\ttps://example.com',
    ];

    for (const raw of links) {
      const result = formatQrResult(raw);
      expect(result.autoOpen).toBe(false);
      expect(result.isLink).toBe(true);
      expect(result.content).toBe(raw.trim());
      expect(result.warning.length).toBeGreaterThan(0);
    }
  });

  it('returns plain text without warnings and still never auto-opens', () => {
    for (const raw of ['Hello world', 'Note: buy milk', 'Meeting at 14:30', '']) {
      const result = formatQrResult(raw);
      expect(result.autoOpen).toBe(false);
      expect(result.isLink).toBe(false);
      expect(result.warning).toBe('');
      expect(result.content).toBe(raw.trim());
    }
  });
});
