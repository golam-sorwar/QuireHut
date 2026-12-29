import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import type { SheetLook } from '@/bindings/SheetLook';
import LargeWorkbook from '@/spreadsheet/LargeWorkbook.vue';
import { boxes, toggled, type Answered } from '@/spreadsheet/ticks';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
afterEach(() => call.mockReset());

const looks = [{ tick: false }, { tick: true }] as unknown as SheetLook[];
const row = (...cells: [string, string, string | null, number][]): Answered => ({
  styles: cells.map(([kind, , , look]) => [kind, look]),
  cells: cells.map(([kind, raw, formula]) => [kind, raw, formula]),
});
const area = { firstRow: 4, columns: [2, 5] };

it('ticks every box until all are ticked, and leaves formulas alone', () => {
  const rows = [
    row(['boolean', '1', null, 1], ['boolean', '0', null, 1]),
    row(['boolean', '0', 'A1>2', 1], ['text', 'x', null, 1]),
  ];
  expect(toggled(looks, area, rows)).toEqual([{ row: 4, column: 5, kind: 'boolean', value: 'TRUE' }]);
  rows[0]!.cells![1]![1] = '1';
  expect(toggled(looks, area, rows).map((e) => [e.column, e.value])).toEqual([
    [2, 'FALSE'],
    [5, 'FALSE'],
  ]);
});
it('makes boxes without losing a value, and takes them away again', () => {
  const rows = [
    row(['text', '', null, 0], ['boolean', '1', null, 0]),
    row(['number', '7', null, 0], ['boolean', '0', 'A1>2', 0]),
  ];
  const made = boxes(looks, area, rows);
  const style = { tick: true };
  expect(made).toMatchObject({ others: 1, off: false });
  expect(made.edits).toEqual([
    { row: 4, column: 2, kind: 'boolean', value: 'FALSE', style },
    { row: 4, column: 5, style },
    { row: 5, column: 2, style },
    { row: 5, column: 5, style },
  ]);
  const all = [row(['boolean', '1', null, 1], ['boolean', '0', null, 0])];
  all[0]!.extra = { 5: { tick: true } };
  expect(boxes(looks, area, all)).toMatchObject({ off: true, edits: [{ style: { tick: false } }, { style: { tick: false } }] });
  all[0]!.extra = { 5: { reset: true } };
  expect(boxes(looks, area, all).off).toBe(false);
});

it('shows the boxes of a file and changes them with a click or the space bar', async () => {
  const values = ['TRUE', 'FALSE', 'Tea'];
  call.mockImplementation(async (_, { kind, params }) => {
    const { version } = params;
    const state = { version, rows: 3, heading: 0, revision: 0, changes: 0, changedSheets: [], canUndo: false, canRedo: false };
    if (['table.open', 'table.preview'].includes(kind))
      return {
        ...state,
        state,
        columns: 1,
        name: 'List',
        sourceColumns: [1],
        book: { sheets: [{ name: 'List' }], notices: [] },
        widths: [],
        notices: [],
        looks,
      };
    if (kind === 'table.change') {
      for (const e of params.edits) if (e.value) values[e.row - 1] = e.value;
      return { ...state, revision: params.revision + 1, changes: 1, dirty: true };
    }
    if (kind === 'table.cell') return { version, source: params.row, cell: { text: values[params.row - 1], formula: null } };
    if (kind === 'table.window')
      return {
        version,
        data: params.rows.map((r: number) => ({
          row: r,
          source: r,
          values: [values[r - 1]],
          styles: [[r === 3 ? 'text' : 'boolean', 1]],
          cells: params.full ? [[r === 3 ? 'text' : 'boolean', values[r - 1], null]] : [],
        })),
      };
    return { version };
  });
  const w = mount(LargeWorkbook, {
    attachTo: document.body,
    props: { file: { name: 'List.xlsx', bytes: 900, handle: 'one', revision: 'x', info: null, error: null } },
  });
  await flushPromises();
  const marks = () => w.findAll('[role=checkbox]').map((b) => b.attributes('aria-checked'));
  expect(marks()).toEqual(['true', 'false']);
  expect(w.get('[role=grid]').text()).toContain('Tea');
  await w.findAll('[role=checkbox]')[1]!.trigger('click');
  await flushPromises();
  expect(marks()).toEqual(['true', 'true']);
  await w.get('[role=grid]').trigger('keydown', { key: ' ' });
  await flushPromises();
  expect(marks()).toEqual(['true', 'false']);
  // Everywhere else the space bar begins to write.
  await w.get('[role=grid]').trigger('keydown', { key: 'ArrowDown' });
  await w.get('[role=grid]').trigger('keydown', { key: ' ' });
  await flushPromises();
  expect(w.get<HTMLTextAreaElement>('textarea[aria-label="Value or formula"]').element.value).toBe(' ');
  w.unmount();
});
