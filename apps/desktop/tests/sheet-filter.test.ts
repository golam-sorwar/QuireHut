import { mount, flushPromises } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { computed } from 'vue';
import type { SheetCell } from '@/bindings/SheetCell';
import WorkbookScreen from '@/spreadsheet/WorkbookScreen.vue';
import { sheetView } from '@/spreadsheet/view';
import { sheetTable, rowNumbers } from '@/spreadsheet/save';
import { dayKey, keep } from '@/spreadsheet/filter';
import { sortRows } from '@/spreadsheet/sort';
import { findCells } from '@/spreadsheet/find';
import { tabVisible } from '@/lib/shortcuts';
import { book, sheet } from './workspace-examples';

const print = vi.hoisted(() => vi.fn(async (_what: string) => {}));
const copy = vi.hoisted(() => vi.fn(async (_text: string) => true));
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), windowDo: print }));
vi.mock('@/lib/clipboard', () => ({ copyText: copy }));
const cell = (column: number, text: string, kind: SheetCell['kind'] = 'text'): SheetCell => ({
  column,
  text,
  raw: text,
  kind,
  formula: null,
  look: 0,
  doubtful: false,
});
function data(hiddenColumns: number[] = []) {
  const rows = [
    { row: 1, cells: [cell(1, 'Campus orders')] },
    { row: 3, cells: ['Order', 'Campus', 'Units', 'Date'].map((v, i) => cell(i + 1, v)) },
  ];
  for (let i = 0; i < 86; i++) {
    const campus = i % 4 === 0 || i === 3 || i === 5 ? 'Cork' : 'Dublin';
    rows.push({
      row: i + 4,
      cells: [
        cell(1, String(127 + i).padStart(6, '0')),
        cell(2, campus),
        cell(3, String(1 + (i % 9)), 'number'),
        cell(4, '2024-02-29', 'date'),
      ],
    });
  }
  const view = sheetView(
    's',
    null,
    { ...book },
    { name: 'Orders', rows: 89, columns: 4, hidden: false },
    { ...sheet, rows, hiddenColumns },
  );
  view.confirmed = true;
  return view;
}
const cleanup: (() => void)[] = [];
function screen(visible = true, hiddenColumns: number[] = []) {
  const view = data(hiddenColumns);
  const wrapper = mount(WorkbookScreen, {
    props: { view },
    attachTo: document.body,
    global: { provide: { [tabVisible as symbol]: computed(() => visible) } },
  });
  cleanup.push(() => wrapper.unmount());
  const button = (name: string) =>
    wrapper.findAll('button').find((b) => b.text().trim() === name || b.attributes('aria-label') === name)!;
  const click = async (name: string) => {
    await button(name).trigger('click');
    await flushPromises();
  };
  const grid = wrapper.get('[role=grid]');
  const key = (key: string, opts: KeyboardEventInit = {}) => grid.trigger('keydown', { key, ...opts });
  return { view, wrapper, click, grid, key };
}
afterEach(() => {
  cleanup.splice(0).forEach((f) => f());
  window.dispatchEvent(new Event('afterprint'));
  vi.clearAllMocks();
});

it('goes to source cells in a sorted view and explains only available grid shortcuts', async () => {
  const { view, wrapper, click, grid, key } = screen(true, [1]);
  await click('Filter Units');
  await click('Descending');
  await click('Edit');
  await click('Go to…');
  const dialog = wrapper.get('[role=dialog]');
  await dialog.get('input').setValue('C4');
  await dialog.get('form').trigger('submit');
  await flushPromises();
  expect(view.selection.firstColumn).toBe(2);
  expect(view.rows[view.selection.firstRow - 1]).toBe(4);
  expect(document.activeElement).toBe(grid.element);
  await click('View');
  await click('Keyboard shortcuts');
  const map = wrapper.get('[role=dialog]');
  expect(map.text()).toContain('Ctrl+G');
  expect(map.text()).toContain('Shift+Space');
  expect(map.text()).not.toContain('Fill down');
  await map.trigger('keydown', { key: 'Escape' });
  await key('g', { ctrlKey: true });
  expect(wrapper.find('[role=dialog] input').exists()).toBe(true);
});

it('filters from a heading, keeps the title and restores 86 rows in source order', async () => {
  const { view, wrapper, click } = screen();
  const original = [...view.rows];
  await click('Filter Campus');
  await wrapper.get('select[aria-label="Value"]').setValue('Cork');
  await click('Apply filter');
  expect(view.rows.slice(0, 7)).toEqual([1, 2, 3, 4, 7, 8, 9]);
  expect(view.rows).toHaveLength(27);
  expect(wrapper.text()).toContain('24 of 86 rows');
  expect(wrapper.text()).toContain('Campus is Cork');
  await click('Clear');
  expect(view.rows).toEqual(original);
  expect(view.order).toBeNull();
});
it('keeps filters and sort on their physical columns after cleaning past a hidden column', async () => {
  const { view, wrapper, click } = screen(true, [1]);
  await click('Filter Campus');
  await wrapper.get('select[aria-label="Value"]').setValue('Cork');
  await click('Apply filter');
  await click('Filter Units');
  await click('Descending');
  const ids = rowNumbers(view, true);
  expect(ids).toHaveLength(24);
  const table = sheetTable(view);
  view.table = {
    ...table,
    headers: [...table.headers, 'Joined'],
    rows: table.rows.map((row) => ({ ...row, cells: [...row.cells, 'new'] })),
  };
  await flushPromises();
  expect(rowNumbers(view, true)).toEqual(ids);
  expect(view.columns).toEqual([2, 3, 4, 5]);
  expect(view.text(4, 1)).toBe('');
  expect(view.text(4, 5)).toBe('new');
  expect(sheetTable(view, ids).rows.every((r) => r.cells[0] === 'Cork')).toBe(true);
  view.table = null;
  await flushPromises();
  expect(rowNumbers(view, true)).toEqual(ids);
});
it('sorts only visible data and offers Original order even when the panel is closed', async () => {
  const { view, wrapper, click } = screen();
  await click('Filter Campus');
  await wrapper.get('select[aria-label="Value"]').setValue('Cork');
  await click('Apply filter');
  const before = [...view.rows];
  await click('Filter Order');
  await click('Descending');
  expect(view.rows).toEqual([1, 2, 3, ...before.slice(3).reverse()]);
  expect(view.panel).toBeNull();
  expect(view.sheet.rows[2]?.cells[0]?.text).toBe('000127');
  await click('Original order');
  expect(view.rows).toEqual(before);
  await click('Clear');
  expect(view.rows).toEqual(view.allRows);
});
it('compares exact numbers, empty fields and words without guessing invalid dates', () => {
  const test = (text: string, op: 'larger' | 'smaller' | 'contains' | 'empty' | 'dates', value: string, end = '') =>
    keep(cell(1, text), { op, value, end }, 'dmy');
  expect(test('9012345678901234568', 'larger', '9012345678901234567')).toBe(true);
  expect(test('-0.2', 'smaller', '-0.1')).toBe(true);
  expect(test('', 'smaller', '1')).toBe(false);
  expect(test('  ', 'empty', '')).toBe(true);
  expect(test('Cork', 'contains', 'OR')).toBe(true);
  expect(test('29/02/2024', 'dates', '2024-02-29', '2024-03-01')).toBe(true);
  expect(test('31/02/2024', 'dates', '2024-02-29', '2024-03-02')).toBe(false);
  expect(dayKey(cell(1, '1', 'date'), '1900')).toBe('1900-01-01');
  expect(dayKey(cell(1, '0', 'date'), '1904')).toBe('1904-01-01');
  expect(dayKey(cell(1, '03/04/2024'), 'mdy')).toBe('2024-03-04');
});
it('sorts numbers stably, with blanks last and without rounding long references', () => {
  const v = data();
  const values = ['9012345678901234568', '9012345678901234567', '', '10', '-1', '10'];
  v.cell = (r) => cell(1, values[r - 1]!, 'number');
  expect(sortRows(v, [1, 2, 3, 4, 5, 6], 1, false)).toEqual([5, 4, 6, 2, 1, 3]);
  expect(sortRows(v, [1, 2, 3, 4, 5, 6], 1, true)).toEqual([1, 2, 4, 6, 5, 3]);
});
it('finds 000127 with Ctrl+F, counts matches and wraps forwards and back through visible rows', async () => {
  const { view, wrapper, key, grid } = screen();
  (grid.element as HTMLElement).focus();
  await key('f', { ctrlKey: true });
  await flushPromises();
  const field = wrapper.get('input[type=search]');
  expect(document.activeElement).toBe(field.element);
  await field.setValue('000127');
  await vi.waitFor(() => expect(view.selection.firstRow).toBe(4));
  expect(wrapper.text()).toContain('1 of 1');
  await field.setValue('cork');
  await vi.waitFor(() => expect(wrapper.text()).toContain('1 of 24'));
  await field.trigger('keydown', { key: 'Enter', shiftKey: true });
  expect(wrapper.text()).toContain('24 of 24');
  expect(view.selection).toMatchObject({ firstRow: 88, firstColumn: 2 });
  await field.trigger('keydown', { key: 'Enter' });
  expect(view.selection).toMatchObject({ firstRow: 4, firstColumn: 2 });
  await field.trigger('keydown', { key: 'Escape' });
  expect(view.panel).toBeNull();
  expect(document.activeElement).toBe(grid.element);
});
it('does not steal shortcuts in hidden tabs or when comparing', async () => {
  const { view, key } = screen(false);
  await key('f', { ctrlKey: true });
  expect(view.panel).toBeNull();
  const other = screen();
  other.view.compare = {} as NonNullable<typeof other.view.compare>;
  await other.key('f', { ctrlKey: true });
  expect(other.view.panel).toBeNull();
});
it('searches stored cells without expanding a sparse rectangle and follows the current view', () => {
  const v = sheetView('s', null, book, { name: 'Orders', hidden: false, rows: 100000, columns: 1000 }, sheet);
  v.cell = () => {
    throw new Error('Empty space should not be scanned');
  };
  expect(findCells(v, '000127')).toEqual([3000]);
  v.order = [1, 3];
  expect(findCells(v, '000127')).toEqual([]);
});
it('shows the visible scope before copying and cancels without changing the clipboard', async () => {
  const { view, wrapper, key, click } = screen();
  await flushPromises();
  view.order = [1, 2, 3, 4, 7, 8];
  await flushPromises();
  view.grid?.select(4, 1);
  view.grid?.select(5, 2, true);
  await key('c', { ctrlKey: true });
  expect(copy).not.toHaveBeenCalled();
  expect(wrapper.get('[role=dialog]').text()).toContain('2 visible rows');
  expect(wrapper.get('[role=dialog]').text()).toContain('2 columns');
  await click('Cancel');
  expect(copy).not.toHaveBeenCalled();
  await key('c', { ctrlKey: true });
  await click('Copy');
  expect(copy).toHaveBeenCalledWith('000127\tCork\r\n000130\tCork');
});
it('prepares only the selected cells as text after print confirmation and clears them afterwards', async () => {
  const { view, wrapper, key, click } = screen();
  await flushPromises();
  view.grid?.select(4, 1);
  view.grid?.select(5, 2, true);
  await key('p', { ctrlKey: true });
  expect(wrapper.get('[role=dialog]').text()).toContain('A4');
  expect(print).not.toHaveBeenCalled();
  await click('Print');
  expect(print).toHaveBeenCalledWith('print');
  expect([...document.querySelectorAll('#sheets td')].map((e) => e.textContent)).toEqual(['000127', 'Cork', '000128', 'Dublin']);
  window.dispatchEvent(new Event('afterprint'));
  expect(document.getElementById('sheets')).toBeNull();
});
it('reapplies the filter to a cleaned table using its chosen heading and source rows', async () => {
  const { view, wrapper, click } = screen();
  await click('Filter Campus');
  await wrapper.get('select[aria-label="Value"]').setValue('Cork');
  await click('Apply filter');
  view.heading = 4;
  view.table = {
    sourceKind: 'clipboard',
    sourceName: 'Sample',
    sheetName: 'Orders',
    availableSheets: [],
    dateConvention: 'ymd',
    encoding: 'utf-8',
    delimiter: '\t',
    warnings: [],
    columns: [],
    headers: ['Number', 'Campus'],
    rows: [
      { sourceRow: 7, cells: ['000400', 'Dublin'] },
      { sourceRow: 16, cells: ['000500', 'Cork'] },
    ],
  };
  await flushPromises();
  expect(view.rows).toEqual([4, 16]);
  expect(view.text(4, 1)).toBe('Number');
  expect(findCells(view, 'number')).toEqual([0]);
  expect(findCells(view, '000500')).toEqual([2]);
  expect(wrapper.text()).toContain('1 of 2 rows');
  await click('Clear');
  expect(view.rows).toEqual([4, 7, 16]);
});
it('returns from a heading button to the grid when the filter is dismissed', async () => {
  const { wrapper, grid, click } = screen();
  await click('Filter Order');
  await wrapper.get('aside').trigger('keydown', { key: 'Escape' });
  expect(document.activeElement).toBe(grid.element);
});
it('restores a filtered and sorted view when revisiting a sheet, scoped to this workbook', async () => {
  const { view, wrapper, click } = screen();
  await click('Filter Campus');
  await wrapper.get('select[aria-label="Value"]').setValue('Cork');
  await click('Apply filter');
  await click('Filter Order');
  await click('Descending');
  const previous = [...view.rows];
  const info = { name: 'Orders', rows: 89, columns: 4, hidden: false };
  const archive = sheetView('s', null, view.book, info, { ...view.sheet, name: 'Archive' });
  await wrapper.setProps({ view: archive });
  expect(archive.rows).toHaveLength(89);
  const returned = sheetView('s', null, view.book, info, view.sheet);
  await wrapper.setProps({ view: returned });
  expect(returned.rows).toEqual(previous);
  expect(wrapper.text()).toContain('24 of 86 rows');
  const other = data();
  await wrapper.setProps({ view: other });
  expect(other.rows).toHaveLength(89);
});
