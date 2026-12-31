import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import WorkGrid from '@/components/grid/WorkGrid.vue';
import LargeWorkbook from '@/spreadsheet/LargeWorkbook.vue';
import WorkbookScreen from '@/spreadsheet/WorkbookScreen.vue';
import { columnsAfter, rowsAfter } from '@/spreadsheet/room';
import { sheetView } from '@/spreadsheet/view';
import { settings } from '@/lib/store';
import { book, sheet } from './workspace-examples';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const range = (firstRow: number, firstColumn: number, lastRow = firstRow, lastColumn = firstColumn) => ({
  firstRow,
  firstColumn,
  lastRow,
  lastColumn,
});
const clean: (() => void)[] = [];
beforeEach(() => {
  settings.keepUnsaved = false;
  call.mockReset();
});
afterEach(() => clean.splice(0).forEach((stop) => stop()));

/** A small sheet with the answers of the worker. */
function list(more: { after?: boolean; empty?: string; name?: string; aside?: unknown } = {}) {
  const cells = new Map([
    ['1,1', 'Item'],
    ['1,2', 'Count'],
    ['2,1', 'Paper'],
    ['2,2', '4'],
    ['3,1', 'Tape'],
    ['3,2', '9'],
  ]);
  const edits: { row: number; column: number; value: string; kind?: string }[] = [];
  const end = () => {
    const at = [...cells.keys()].map((k) => k.split(',').map(Number) as [number, number]);
    return { rows: Math.max(...at.map(([r]) => r)), columns: Math.max(...at.map(([, c]) => c)) };
  };
  const shape = () => ({ ...end(), sourceColumns: Array.from({ length: end().columns }, (_, i) => i + 1), heading: 1 });
  const state = () => ({
    ...shape(),
    revision: edits.length,
    changes: edits.length,
    dirty: edits.length > 0,
    canUndo: edits.length > 0,
    canRedo: false,
    changedSheets: [],
    ...(more.after === false ? {} : { after: { row: end().rows + 1, column: end().columns + 1, hidden: [] } }),
  });
  call.mockImplementation(async (name, args) => {
    if (name !== 'runTool') return;
    const { kind, params } = args as {
      kind: string;
      params: {
        version: number;
        rows: number[];
        columns: number[];
        edits: typeof edits;
        source: number;
        row: number;
        column: number;
      };
    };
    const { version } = params;
    if (['table.open', 'table.preview', 'table.view'].includes(kind))
      return {
        version,
        ...shape(),
        name: 'List',
        widths: [],
        looks: [{ align: 'left' }],
        aside: more.aside,
        notices: [],
        book: { sheets: [{ name: 'List' }], notices: [] },
        state: state(),
      };
    if (kind === 'table.window') {
      const { rows, columns } = params;
      const typed = (row: number, c: number) => edits.find((e) => e.row === row && e.column === c)?.kind ?? 'text';
      const line = (row: number) => ({
        row,
        source: row,
        values: columns.map((c) => cells.get(row + ',' + c) ?? ''),
        styles: columns.map((c) => [typed(row, c), 0, false]),
      });
      return { version, data: rows.map(line) };
    }
    if (kind === 'table.change') {
      for (const e of params.edits) {
        edits.push(e);
        cells.set(e.row + ',' + e.column, e.value);
      }
      return { version, ...state() };
    }
    if (kind === 'table.position') return { version, row: params.source };
    if (kind === 'table.cell') {
      const text = cells.get(params.row + ',' + params.column) ?? '';
      const cell =
        more.empty === undefined
          ? { text, raw: text, kind: 'text' }
          : { text: '', raw: '', kind: 'number', formula: 'A1', doubtful: true };
      return { version, source: params.row, cell, empty: more.empty || null };
    }
    return { version };
  });
  const w = mount(LargeWorkbook, {
    attachTo: document.body,
    props: { file: { name: more.name ?? 'List.csv', bytes: 90, handle: 'one', revision: 'x', info: null, error: null } },
  });
  clean.push(() => w.unmount());
  const grid = () => w.get('[role=grid]');
  const press = async (key: string, more: KeyboardEventInit = {}) => {
    await grid().trigger('keydown', { key, ...more });
    await flushPromises();
  };
  const line = () => w.get<HTMLTextAreaElement>('[aria-label="Value or formula"]');
  const type = async (text: string, key = 'Enter') => {
    await press(text[0]!);
    await line().setValue(text);
    await line().trigger('keydown', { key });
    await flushPromises();
  };
  return { w, grid, press, line, type, edits, cells };
}

it('counts the empty rows and columns after the data up to the limits of a sheet', () => {
  const after = { row: 1048570, column: 5, hidden: [[6, 7]] as [number, number][] };
  expect(rowsAfter(after, 50)).toBe(7);
  expect(columnsAfter(after, 4)).toEqual([5, 8, 9, 10]);
  expect(columnsAfter({ ...after, column: 16383 }, 10)).toEqual([16383, 16384]);
});

describe('typing after the last row', () => {
  it('goes on below the data and never returns to the cell that was just written', async () => {
    const s = list();
    await flushPromises();
    // At least 50 empty rows and 10 empty columns, and none of them is counted.
    expect(Number(s.grid().attributes('aria-rowcount'))).toBeGreaterThanOrEqual(1 + 3 + 50);
    expect(Number(s.grid().attributes('aria-colcount'))).toBeGreaterThanOrEqual(1 + 2 + 10);
    expect(s.w.text()).toContain('2 rows');
    await s.press('End', { ctrlKey: true });
    await s.press('Home');
    await s.type('Glue');
    await s.type('Pens');
    await s.type('Ink');
    expect(s.edits.map((e) => [e.row, e.column, e.value])).toEqual([
      [3, 1, 'Glue'],
      [4, 1, 'Pens'],
      [5, 1, 'Ink'],
    ]);
    // Beside the data it goes on in the same way.
    await s.press('ArrowRight');
    await s.press('ArrowRight');
    await s.type('note', 'Tab');
    await s.type('more', 'Tab');
    expect(s.edits.slice(3).map((e) => [e.row, e.column])).toEqual([
      [6, 3],
      [6, 4],
    ]);
  });
  it('puts a number typed in an empty cell on the right and a text on the left', async () => {
    const s = list({ name: 'List.xlsx' });
    await flushPromises();
    await s.press('End', { ctrlKey: true });
    await s.press('ArrowDown');
    await s.type('12');
    await s.type('dozen');
    const side = (row: number) => s.w.get(`[aria-rowindex="${row + 1}"] [aria-colindex="3"] .entry`).attributes('style');
    expect(side(4)).toContain('text-align: right');
    expect(side(5)).toContain('text-align: left');
  });
  it('stops with a message where no row can follow, and still lets the value be changed', async () => {
    const s = list({ after: false });
    await flushPromises();
    await s.press('End', { ctrlKey: true });
    await s.press('Home');
    await s.type('Glue');
    expect(s.w.text()).toContain('This is the last row of the sheet.');
    await s.press('P');
    // Whoever types on without looking ends with Enter, which changes nothing either.
    await s.press('Enter');
    expect(s.w.text()).toContain('The value in this cell was just written.');
    expect(s.edits.map((e) => e.value)).toEqual(['Glue']);
    await s.press('F2');
    expect(s.line().element.value).toBe('Glue');
    await s.line().trigger('keydown', { key: 'Escape' });
    // After another cell was chosen, typing replaces a value as always.
    await s.press('ArrowUp');
    await s.press('ArrowDown');
    await s.type('Pens');
    expect(s.edits.map((e) => e.value)).toEqual(['Glue', 'Pens']);
  });
  it('shows one button for a group that ends with the last row or column', async () => {
    const group = (last: number) => ({ first: 2, last, level: 1, folded: false });
    const s = list({ aside: { groups: { rows: [group(3)], columns: [group(2)], before: [false, false] } } });
    await flushPromises();
    expect(s.w.findAll('[aria-label="Fold rows 2 to 3"]')).toHaveLength(1);
    expect(s.w.findAll('[aria-label="Fold columns B to B"]')).toHaveLength(1);
  });
  it('says why a formula without a saved result stays empty', async () => {
    const s = list({ empty: 'The function NOSUCH is not supported here.' });
    await flushPromises();
    expect(s.w.text()).toContain('This formula stays empty. The function NOSUCH is not supported here.');
  });
});

describe('empty cells after the data in the grid', () => {
  const rows = 3,
    columns = 2;
  const show = () => {
    const cell = (r: number, c: number) => (r <= rows && c <= columns ? 'x' : '');
    const w = mount(WorkGrid, { attachTo: document.body, props: { rows, columns, cell, roomRows: 50, roomColumns: 10 } });
    clean.push(() => w.unmount());
    const press = (key: string, more: KeyboardEventInit = {}) => w.get('[role=grid]').trigger('keydown', { key, ...more });
    return { press, selected: () => w.emitted('update:selection')?.at(-1)?.[0] };
  };
  it('are reached with the arrow keys, but belong to no whole row, column or sheet', async () => {
    const { press, selected } = show();
    await press('End', { ctrlKey: true });
    expect(selected()).toEqual(range(3, 2));
    await press('ArrowDown');
    await press('ArrowRight');
    expect(selected()).toEqual(range(4, 3));
    await press('Home', { ctrlKey: true });
    await press('ArrowDown', { ctrlKey: true });
    expect(selected()).toEqual(range(3, 1));
    await press(' ', { ctrlKey: true });
    expect(selected()).toEqual(range(1, 1, 3, 1));
    await press(' ', { shiftKey: true });
    expect(selected()).toEqual(range(3, 1, 3, 2));
    await press('a', { ctrlKey: true });
    expect(selected()).toEqual(range(1, 1, 3, 2));
  });
});

describe('a sheet with its own reading', () => {
  const file = { handle: 'file', revision: 'one', name: book.name, bytes: 1024, info: null, error: null };
  const show = () => {
    const view = sheetView('room', file, book, book.sheets[0]!, sheet);
    const w = mount(WorkbookScreen, {
      props: { id: 'room', view, views: [view], visible: true, state: 'ready', busy: '', error: '' } as never,
      attachTo: document.body,
    });
    clean.push(() => w.unmount());
    const grid = w.get('[role=grid]');
    const type = async (text: string) => {
      await grid.trigger('keydown', { key: text[0] });
      await flushPromises();
      const line = w.get<HTMLTextAreaElement>('textarea');
      await line.setValue(text);
      await line.trigger('keydown', { key: 'Enter' });
      await flushPromises();
    };
    return { view, w, grid, type };
  };
  it('goes on below its last row too, and stops where a sorted view ends', async () => {
    const { view, w, grid, type } = show();
    const last = view.rows.length;
    await grid.trigger('keydown', { key: 'End', ctrlKey: true });
    await grid.trigger('keydown', { key: 'Home' });
    await grid.trigger('keydown', { key: 'ArrowDown' });
    await type('Glue');
    await type('Pens');
    expect([view.text(last + 1, 1), view.text(last + 2, 1)]).toEqual(['Glue', 'Pens']);
    expect(view.rows).toHaveLength(last + 2);
    view.order = [1, 5, 6];
    await flushPromises();
    await grid.trigger('keydown', { key: 'End', ctrlKey: true });
    await grid.trigger('keydown', { key: 'Home' });
    await type('Ink');
    expect(w.text()).toContain('This is the last row shown.');
    await grid.trigger('keydown', { key: 'T' });
    await flushPromises();
    expect(w.text()).toContain('The value in this cell was just written.');
    expect(view.text(6, 1)).toBe('Ink');
  });
});
