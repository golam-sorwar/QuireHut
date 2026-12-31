import { afterEach, describe, expect, it, vi } from 'vitest';
import { plainPage, tint, type Page } from '@/spreadsheet/aside';
import {
  chartPart,
  dividedIn,
  endsOf,
  pagesOf,
  plan,
  printSheet,
  remarkPart,
  sheetPage,
  split,
  words,
  type Part,
  type PrintData,
} from '@/spreadsheet/pages';
import { moved } from '@/spreadsheet/edit';
import { formatOf, special, type Copied } from '@/spreadsheet/special';
import { areasOf, explained, helpFor } from '@/spreadsheet/functions';
import { splitTexts, withoutRepeats } from '@/spreadsheet/tidy';
import { drawn } from '@/spreadsheet/highlight';
import type { Look } from '@/spreadsheet/figure';
import { leftOut } from '@/spreadsheet/leftOut';
import { readPaper } from '@/spreadsheet/paper';

const windowDo = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), windowDo }));

const data = (rows: number, columns: number, more: Partial<PrintData> = {}): PrintData => ({
  file: 'Plan.xlsx',
  sheet: 'Data',
  most: 0,
  titleRows: [],
  titleColumns: [],
  columns: Array.from({ length: columns }, (_, i) => ({ source: i + 1, width: 100 })),
  rows: Array.from({ length: rows }, (_, r) => ({
    source: r + 1,
    cells: Array.from({ length: columns }, (_, c) => ({ text: `${r + 1}/${c + 1}` })),
  })),
  ...more,
});
const heights = (n: number) => Array.from({ length: n }, () => 20);
afterEach(() => (document.body.innerHTML = ''));

const look: Look = {
  kind: 'Column',
  title: 'Sales',
  ...{ firstRow: 1, lastRow: 3, firstColumn: 1, lastColumn: 2, across: false, names: true, labels: true },
  ...{ colours: [], values: false, legend: true, trend: false, xTitle: '', yTitle: '', min: null, max: null },
};
const shown = { labels: ['Mon', 'Tue'], places: [null, null], series: [{ name: 'Tea', values: [3, 5] }] };

describe('charts on paper', () => {
  const chart = (row: number, height: number) => ({
    key: 'Data/1',
    name: 'Sales',
    row,
    column: 1,
    x: 10,
    y: 5,
    width: 180,
    height,
    look,
    data: shown,
  });
  const pagesFor = (row: number, height: number) => {
    const sheet = data(100, 4, { titleRows: [0], charts: [chart(row, height)] });
    const page = plainPage(),
      sizes = heights(100);
    const made = plan(sheet, page, sizes);
    const paper = made.pages.map((_, i) =>
      sheetPage({ data: sheet, page, plan: made }, i, { number: i + 1, total: made.pages.length, start: !i }),
    );
    return { sheet, page, made, boxes: paper.map((p) => p.querySelector<HTMLElement>('.floats > div')), paper };
  };
  it('keeps a chart whole on one page at its cells, below a repeated heading', () => {
    const plainEnd = plan(data(100, 4, { titleRows: [0] }), plainPage(), heights(100)).pages[0]!.rows.at(-1)!;
    const { made, boxes, paper } = pagesFor(plainEnd - 3, 200);
    // The page ends before the chart instead of going through it.
    expect(made.pages[0]!.rows.at(-1)).toBe(plainEnd - 4);
    expect(boxes.map((b) => !!b)).toEqual(made.pages.map((_, i) => i === 1));
    expect([boxes[1]!.style.left, boxes[1]!.style.top]).toEqual(['110px', '5px']);
    expect(paper[1]!.querySelector<HTMLElement>('.floats')!.style.top).toBe('20px');
    const svg = boxes[1]!.querySelector('svg')!;
    expect(svg.querySelector('desc')?.textContent).toContain('Tea: 2 values, lowest 3, highest 5');
    expect(svg.querySelector('path[fill^="url(#"]')?.getAttribute('fill')).toBe(`url(#${svg.querySelector('pattern')!.id})`);
  });
  it('goes on with a chart that is larger than a page', () => {
    const { made, boxes, sheet, page } = pagesFor(2, 1500);
    // It is said, and the chart can have a page of its own instead.
    expect(dividedIn({ data: sheet, page, plan: made }).map((c) => c.name)).toEqual(['Sales']);
    const alone = chartPart(sheet, page, chart(2, 1500));
    expect(alone.plan.pages).toHaveLength(1);
    expect(alone.plan.cut || dividedIn(alone).length).toBeFalsy();
    expect(sheetPage(alone, 0, { number: 1, total: 1, start: false }).querySelectorAll('svg')).toHaveLength(1);
    expect(boxes.filter(Boolean)).toHaveLength(2);
    // Without the repeated heading, the second part starts where the first one ended.
    expect(parseFloat(boxes[1]!.style.top)).toBe(5 - (made.pages[0]!.rows.length - 2) * 20);
  });
  it('prints as far as the charts go, and counts what it leaves out', async () => {
    const place = { row: 2, column: 4, x: 0, y: 0, width: 200, height: 100 };
    const own = { id: 1, row: 2, column: 4, place, look, own: true, data: shown };
    const ask = async (name: string, params: Record<string, unknown> = {}) => {
      if (name === 'position') return { row: 2, column: 2 };
      if (params.charts) return { data: [], charts: [own, { ...own, id: 2, look: null }], pictures: [{}], morePictures: 1 };
      const [rows, columns] = [params.rows as number[], params.columns as number[]];
      expect(Math.max(...rows) <= 2 && Math.max(...columns) <= 2).toBe(true);
      return { data: rows.map((row) => ({ row, source: row, values: columns.map(String), styles: [] })) };
    };
    const source = { file: 'Plan.xlsx', name: 'Data', rows: 2, columns: 2, heading: 1, frozen: { rows: 0, columns: 0 } };
    const more = { widths: [], sourceColumns: [1, 2], looks: [], fresh: false };
    const paper = await readPaper(ask as Parameters<typeof readPaper>[0], { ...source, ...more }, 'sheet');
    expect(paper.columns.map((c) => c.source)).toEqual([1, 2, 3, 4, 5]);
    expect(paper.rows.map((r) => r.source)).toEqual([1, 2, 3, 4, 5, 6]);
    expect(paper.charts).toMatchObject([{ row: 1, column: 3, width: 200 }]);
    expect(leftOut(paper.left!, 'this copy')).toBe('1 chart and 2 pictures are left out of this copy.');
    // The chart stands beside the chosen cells, so nothing of it is missing from them.
    const part = { firstRow: 1, firstColumn: 1, lastRow: 2, lastColumn: 2 };
    const some = await readPaper(ask as Parameters<typeof readPaper>[0], { ...source, ...more }, 'selection', part);
    expect(some.columns).toHaveLength(2);
    expect(some.left).toEqual({ charts: 0, outside: 0, pictures: 2 });
  });
});

describe('pages of a sheet', () => {
  it('puts every row on one page exactly once, and repeats the heading', () => {
    expect(split([10, 10, 10, 10, 10], 30, [], new Set())).toEqual([
      [0, 1, 2],
      [3, 4],
    ]);
    expect(split([10, 10, 10, 10, 10], 30, [0], new Set())).toEqual([
      [0, 1, 2],
      [0, 3, 4],
    ]);
    expect(split([10, 10, 10, 10], 100, [], new Set([1]))).toEqual([
      [0, 1],
      [2, 3],
    ]);
    expect(split([10, 10, 10, 10, 10], 100, [0], new Set(), 2)).toEqual([
      [0, 1, 2],
      [0, 3, 4],
    ]);
    // A row that is higher than the page still gets one.
    expect(split([10, 90, 10], 30, [], new Set())).toEqual([[0], [1], [2]]);
    const all = plan(data(400, 20, { titleRows: [0] }), plainPage(), heights(400));
    const seen = new Set(all.pages.flatMap((p) => p.rows.flatMap((r) => p.columns.map((c) => r + ',' + c))));
    expect(seen.size).toBe(8000);
    expect(all.pages.every((p) => p.rows[0] === 0)).toBe(true);
    expect(all.cut).toBe(false);
  });
  it('makes the columns fit on one page, and never larger than they are', () => {
    const page = { ...plainPage(), paper: 'a4' as const, fit: [1, 0] as [number, number] };
    const wide = plan(data(100, 20), page, heights(100));
    expect(wide.pages.every((p) => p.columns.length === 20)).toBe(true);
    expect(wide.scale).toBeLessThan(0.4);
    expect(wide.pages.length).toBeGreaterThan(0);
    expect(plan(data(3, 2), page, heights(3)).scale).toBe(1);
    const one = plan(data(200, 20), { ...page, fit: [1, 1] }, heights(200));
    expect(one.pages).toHaveLength(1);
  });
  it('leaves breaks out of a direction that is fitted, and never shrinks for pages that must stay', () => {
    const page = { ...plainPage(), paper: 'a4' as const, breaks: [15], columnBreaks: [1] };
    const one = plan(data(30, 3), { ...page, fit: [1, 1] }, heights(30));
    expect([one.pages.length, one.scale]).toEqual([1, 1]);
    // Only the width is fitted, so the break between rows stays.
    const wide = plan(data(30, 3), { ...page, fit: [1, 0] }, heights(30));
    expect([wide.pages.length, wide.scale]).toEqual([2, 1]);
    const chosen = plan(data(30, 3, { most: 10 }), { ...page, breaks: [], fit: [1, 1] }, heights(30));
    expect([chosen.pages.length, chosen.scale]).toEqual([3, 1]);
  });
  it('says when a repeated heading leaves too little of the page for a row', () => {
    const page = { ...plainPage(), paper: 'a4' as const };
    expect(plan(data(2, 1, { titleRows: [0] }), page, [400, 700]).cut).toBe(true);
    expect(plan(data(2, 1), page, [400, 700]).cut).toBe(false);
  });
  it('says when something is larger than the page', () => {
    const big = data(2, 1, { columns: [{ source: 1, width: 5000 }] });
    expect(plan(big, plainPage(), heights(2)).cut).toBe(true);
  });
  it('shows file text as text, with the header, the names and the page number', () => {
    const page = { ...plainPage(), headings: true, first: 4 };
    page.header = ['', '{sheet}', ''];
    page.footer = ['', '', '{page} of {pages}'];
    const sheet = data(2, 2);
    sheet.rows[0]!.cells[0]!.text = '<img src=x onerror=alert(1)>';
    const paper = sheetPage({ data: sheet, page, plan: plan(sheet, page, heights(2)) }, 0, { number: 4, total: 1, start: true });
    expect(paper.querySelector('img')).toBeNull();
    expect(paper.textContent).toContain('<img src=x');
    expect(paper.querySelector('header')!.textContent).toBe('Data');
    expect(paper.querySelector('footer')!.textContent).toBe('4 of 1');
    expect([...paper.querySelectorAll('.names td')].map((c) => c.textContent)).toEqual(['', 'A', 'B']);
    expect(words('{file} {other}', { page: 1, pages: 2, sheet: 's', file: '{page}' })).toBe('{page} {other}');
  });
});
describe('pages of a file', () => {
  const part = (sheet: string, rows: number, more: Partial<Page> = {}, remarks?: PrintData['remarks']): Part => {
    const page = { ...plainPage(), paper: 'a4' as const, ...more };
    const cells = data(rows, 1, { sheet, ...(remarks ? { remarks } : {}) });
    return { data: cells, page, plan: plan(cells, page, heights(rows)) };
  };
  it('counts on over all sheets, and starts again where a sheet says so', () => {
    const parts = [part('A', 60), part('B', 5), part('C', 60, { first: 10 })];
    const all = pagesOf(parts);
    expect(all.map((p) => [p.part.data.sheet, p.spot.number, p.spot.start])).toEqual([
      ['A', 1, true],
      ['A', 2, false],
      ['B', 3, true],
      ['C', 10, true],
      ['C', 11, false],
    ]);
    expect(all.every((p) => p.spot.total === 5)).toBe(true);
  });
  it('gives the first page and the even pages their own texts', () => {
    const own = part('A', 130, {
      own: [true, true],
      header: ['', 'all', ''],
      firstHeader: ['', 'cover', ''],
      evenHeader: ['{page}', '', ''],
    });
    const header = ({ part: p, index, spot }: ReturnType<typeof pagesOf>[number]) =>
      sheetPage(p, index, spot).querySelector('header')?.textContent;
    expect(pagesOf([own]).map(header)).toEqual(['cover', '2', 'all']);
    own.page.own = [false, false];
    expect(pagesOf([own]).map(header)).toEqual(['all', 'all', 'all']);
  });
  it('lists the comments after the cells when that is asked for', () => {
    const remarks = [{ at: 'B4', text: '<b>Ask Kim</b>' }];
    const plain = part('A', 5, {}, remarks);
    expect(remarkPart(plain.data, plain.page)).toBeUndefined();
    const list = remarkPart(plain.data, { ...plain.page, notes: 'end', footer: ['', '{page}', ''] })!;
    const last = pagesOf([plain, list]).at(-1)!;
    expect(last.spot).toEqual({ number: 2, total: 2, start: false });
    const paper = sheetPage(last.part, last.index, last.spot);
    expect(paper.querySelector('td b')).toBeNull();
    expect(paper.textContent).toBe('B4<b>Ask Kim</b>2');
  });
  it('ends a page at a break whose row is hidden, and never prints a repeated heading alone', () => {
    const page = { ...plainPage(), breaks: [3] };
    const some = data(6, 1);
    some.rows = some.rows.filter((r) => r.source !== 3);
    expect([...endsOf(some, page).rows]).toEqual([1]);
    const chosen = data(20, 1, { titleRows: [0] });
    chosen.rows = chosen.rows.filter((r) => r.source === 1 || r.source > 9);
    expect([...endsOf(chosen, page).rows]).toEqual([]);
    // In another order of the rows only the row itself counts.
    some.rows.reverse();
    expect([...endsOf(some, page).rows]).toEqual([]);
  });
  it('prints sheets of both directions on one kind of paper', async () => {
    windowDo.mockImplementationOnce(async () => {
      const papers = [...document.querySelectorAll<HTMLElement>('#sheets > .sheet-page')];
      expect(papers.map((p) => [p.style.width, p.style.height])).toEqual([
        ['210mm', '297mm'],
        ['210mm', '297mm'],
      ]);
      expect(papers[1]!.querySelector<HTMLElement>('.sheet-page')!.style.transform).toBe(
        'translateX(210mm) scale(1) rotate(90deg)',
      );
      window.dispatchEvent(new Event('afterprint'));
    });
    await printSheet([part('A', 3), part('B', 3, { landscape: true })]);
    expect(windowDo).toHaveBeenCalledTimes(1);
  });
});
describe('paste special', () => {
  it('moves relative places and leaves fixed ones, texts and names alone', () => {
    expect(moved('=A1+$B$2+C$3+$D4', 2, 1)).toBe('=B3+$B$2+D$3+$D6');
    expect(moved('=SUM(A1:B2)&"A1"&LOG10(5)&Rate2024x', 1, 0)).toBe('=SUM(A2:B3)&"A1"&LOG10(5)&Rate2024x');
    expect(moved("='Year A1'!A1+Data!B2", 1, 1)).toBe("='Year A1'!B2+Data!C3");
    expect(() => moved('=A1', -1, 0)).toThrow('outside the sheet');
  });
  const cell = (kind: string, raw: string, formula: string | null = null) => ({ kind, raw, formula, style: { bold: true } });
  const from: Copied = {
    address: 'A1:B2',
    columns: [1, 2],
    widths: [80, 90],
    rows: [
      { source: 1, cells: [cell('text', '=x'), cell('number', '3')] },
      { source: 2, cells: [cell('number', '6', 'B1*2'), cell('text', '')] },
    ],
  };
  const at = { row: 5, column: 3, rows: [5, 6], columns: [3, 4] };
  it('pastes the values, the formulas or the look', () => {
    expect(special(from, at, 'values', false)).toEqual([
      { row: 5, column: 3, kind: 'text', value: '=x' },
      { row: 5, column: 4, kind: 'number', value: '3' },
      { row: 6, column: 3, kind: 'number', value: '6' },
      { row: 6, column: 4, kind: 'clear', value: '' },
    ]);
    expect(special(from, at, 'formulas', false)[2]).toEqual({ row: 6, column: 3, kind: 'formula', value: '=D5*2' });
    const look = special(from, at, 'format', false);
    expect(look.every((e) => e.kind === undefined && e.style!.bold && e.style!.fill === 'none')).toBe(true);
  });
  it('points at the right cells when rows and columns are hidden here or there', () => {
    const copied: Copied = {
      ...from,
      columns: [1, 4],
      rows: [
        { source: 2, cells: [cell('text', 'a'), cell('number', '4', 'C2*2')] },
        { source: 3, cells: [cell('text', 'b'), cell('number', '6', 'C3*2')] },
      ],
    };
    const edits = special(copied, { row: 3, column: 2, rows: [3, 5], columns: [2, 6] }, 'formulas', false);
    expect(edits.filter((e) => e.kind === 'formula')).toEqual([
      { row: 3, column: 3, kind: 'formula', value: '=E3*2' },
      { row: 4, column: 3, kind: 'formula', value: '=E5*2' },
    ]);
  });
  it('reads the number format from what a cell shows, and leaves out the ones it cannot choose', () => {
    expect(formatOf('number', '0.25', '25%')).toEqual({ format: 'percent', decimals: 0 });
    expect(formatOf('number', '-1234.5', '-€1,234.50')).toEqual({ format: 'currency', decimals: 2, symbol: '€' });
    expect(formatOf('number', '1234.5', '1,234.50')).toEqual({ format: 'number', decimals: 2 });
    expect(formatOf('number', '0.25', '0.25')).toEqual({ format: 'general' });
    expect(formatOf('date', '2026-01-06', '6-Jan-26')).toEqual({ format: 'date' });
    for (const [raw, text] of [
      ['5', '5 kg'],
      ['-5', '(5.00)'],
      ['1234.5', '1234.50'],
      ['0.3333333333', '0.333333'],
    ])
      expect(formatOf('number', raw!, text!)).toEqual({});
    expect(formatOf('text', '25%', '25%')).toEqual({});
  });
  it('turns rows into columns, but no formulas', () => {
    expect(special(from, at, 'values', true).map((e) => [e.row, e.column, e.value])).toEqual([
      [5, 3, '=x'],
      [5, 4, '6'],
      [6, 3, '3'],
      [6, 4, ''],
    ]);
    expect(() => special(from, at, 'all', true)).toThrow('Paste their values');
  });
});
describe('help with formulas', () => {
  it('follows the part that is being written', () => {
    expect(helpFor('=VLOOKUP(A1,')).toMatchObject({ name: 'VLOOKUP', at: 1 });
    expect(helpFor('=IF(SUM(A1:A3)>2,"a,b",')).toMatchObject({ name: 'IF', at: 2 });
    expect(helpFor('=SUM(1,2,3,4,')).toMatchObject({ name: 'SUM', at: 2 });
    expect(helpFor('=IF((A1+B1)*2,')).toMatchObject({ name: 'IF', at: 1 });
    expect(helpFor('=SUM(A1)')).toBeUndefined();
    expect(helpFor('=UNKNOWN(')).toBeUndefined();
    expect(helpFor('sum(')).toBeUndefined();
  });
  it('finds the cells of this sheet and explains errors', () => {
    expect(areasOf("=SUM(B3:A1)+Data!C4+'Other'!A1+$A$1", 'data')).toEqual([
      { area: [1, 1, 3, 2], colour: 0 },
      { area: [4, 3, 4, 3], colour: 1 },
      { area: [1, 1, 1, 1], colour: 3 },
    ]);
    expect(explained('#DIV/0!')).toContain('zero');
    expect(explained('Total')).toBeUndefined();
  });
});
it('puts the colours of a rule over the look of a cell and keeps its lines', () => {
  const look = drawn({ bold: true, fill: '#ffffff', underline: true, edges: ['thin #000000', null, null, null] });
  const next = tint(look, { fill: '#ff0000', bold: false, strike: true, bar: [0.5, '#00ff00', false] });
  expect(next).toMatchObject({ fill: '#ff0000', bold: false, line: 'underline line-through' });
  expect((next.images as { backgroundSize: string }).backgroundSize).toBe('100% 1px, 50% 100%');
  expect(tint(look, undefined)).toBe(look);
});
describe('tidy a selection', () => {
  const cell = (raw: string, kind = 'text', formula: string | null = null) => ({ kind, raw, formula });
  it('splits texts and keeps what is in quotation marks together', () => {
    expect(splitTexts(['a, b,c', '"x, y", z', 'said "no", yes', ''], ',')).toEqual([
      ['a', 'b', 'c'],
      ['x, y', 'z'],
      ['said "no"', 'yes'],
      [''],
    ]);
    expect(splitTexts(['Ann  Maria Lee'], ' ')).toEqual([['Ann', 'Maria', 'Lee']]);
    expect(splitTexts(['1 - 2'], ' - ')).toEqual([['1', '2']]);
    expect(() => splitTexts(['a'], '')).toThrow('Choose the character');
  });
  it('takes repeated rows out and moves the others up, with their kinds', () => {
    const rows = [
      [cell('Ann'), cell('1', 'number')],
      [cell('ann '), cell('1', 'number')],
      [cell(''), cell('')],
      [cell('Ben'), cell('0002')],
    ];
    expect(withoutRepeats(rows, [0, 1], { row: 5, column: 2 })).toEqual({
      gone: 1,
      edits: [
        { row: 6, column: 2, kind: 'clear', value: '' },
        { row: 6, column: 3, kind: 'clear', value: '' },
        { row: 7, column: 2, kind: 'text', value: 'Ben' },
        { row: 7, column: 3, kind: 'text', value: '0002' },
        { row: 8, column: 2, kind: 'clear', value: '' },
        { row: 8, column: 3, kind: 'clear', value: '' },
      ],
    });
    expect(withoutRepeats(rows.slice(2), [0], { row: 1, column: 1 }).gone).toBe(0);
    expect(() => withoutRepeats([[cell('1', 'number', 'A1')]], [0], { row: 1, column: 1 })).toThrow('formulas');
  });
});
