import { describe, expect, it } from 'vitest';
import { borderStyle, edgeImages, edgesOf, turnStyle } from '@/spreadsheet/borders';
import type { Style } from '@/spreadsheet/edit';

const area = { firstRow: 2, lastRow: 4, firstColumn: 3, lastColumn: 5 };
const at = (kind: Parameters<typeof borderStyle>[0], row: number, column: number) =>
  (borderStyle(kind, 'medium #aa0000') as (r: number, c: number, a: typeof area) => Style)(row, column, area);

describe('borders of a selection', () => {
  it('draws around it, through it or on one side only', () => {
    expect(at('outer', 2, 3)).toEqual({ borderTop: 'medium #aa0000', borderLeft: 'medium #aa0000' });
    expect(at('outer', 3, 4)).toEqual({});
    expect(at('inner', 2, 3)).toEqual({ borderRight: 'medium #aa0000', borderBottom: 'medium #aa0000' });
    expect(at('bottom', 4, 4)).toEqual({ borderBottom: 'medium #aa0000' });
    expect(at('bottom', 3, 4)).toEqual({});
    expect(Object.keys(at('all', 3, 4))).toHaveLength(4);
    expect(new Set(Object.values(at('none', 3, 4)))).toEqual(new Set(['none']));
  });
  it('keeps the lines of the file on the sides nobody changed', () => {
    const file = ['thin #000000', null, 'double #00aa00', null];
    expect(edgesOf(file)).toEqual(['thin #000000', undefined, 'double #00aa00', undefined]);
    expect(edgesOf(file, { borderTop: 'none', borderLeft: 'dashed #0000ff' })).toEqual([
      undefined,
      undefined,
      'double #00aa00',
      'dashed #0000ff',
    ]);
    // Copies of unfinished work from before still say yes or no for the whole cell.
    expect(edgesOf(file, { border: true })).toEqual(['thin', 'thin', 'thin', 'thin']);
    expect(edgesOf(file, { border: false })).toEqual([undefined, undefined, undefined, undefined]);
  });
  it('never puts words of a file into the style of the page', () => {
    const drawn = edgeImages(['thin url(http://example.com/x)', undefined, 'strange #12', 'thick #112233']);
    expect(JSON.stringify(drawn)).not.toContain('example.com');
    expect(drawn.backgroundImage).toContain('#112233');
    expect(drawn.backgroundSize).toBe('100% 1px, 100% 1px, 3px 100%');
    expect(edgeImages([undefined, undefined, undefined, undefined])).toEqual({});
  });
  it('turns the text and nothing else', () => {
    expect(turnStyle(0)).toBeUndefined();
    expect(turnStyle(90)).toEqual({ display: 'inline-block', transform: 'rotate(-90deg)' });
    expect(turnStyle(255)).toEqual({ writingMode: 'vertical-lr', textOrientation: 'upright' });
  });
});
