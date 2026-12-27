import { afterEach, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { DataTable } from '@/bindings/DataTable';
import { sheetView } from '@/spreadsheet/view';
import { isSpreadsheet } from '@/spreadsheet/open';
import { chooseRange } from '@/spreadsheet/range';
import SpreadsheetStudio from '@/views/SpreadsheetStudio.vue';
import DataStudio from '@/views/DataStudio.vue';
import { book, sheet } from './workspace-examples';

it('opens CSV, TSV, XLSX, XLSM and ODS directly based on the final extension, regardless of case', () => {
  expect(['orders.csv', 'SCHEDULE.TSV', 'costs.Xlsx', 'book.xlsm', 'Archive.ODS'].every(isSpreadsheet)).toBe(true);
  expect(
    ['orders.csv.exe', 'copy.xlsx.bak', 'text.txt', 'prices.xls', 'book.xlsm.exe', 'Archive.ods.bak', 'csv', 'data.json'].some(
      isSpreadsheet,
    ),
  ).toBe(false);
});
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const sample: OpenedFile = { handle: 'first', revision: 'a', name: book.name, bytes: 1024, error: null, info: null };
const second: DataTable = {
  sourceName: 'later.xlsx',
  sourceKind: 'xlsx',
  headers: ['Order', 'Total'],
  columns: [],
  rows: [{ sourceRow: 2, cells: ['000127', ''] }],
  warnings: [],
  sheetName: 'January',
  availableSheets: ['January', 'February'],
  delimiter: null,
  encoding: 'utf-8',
  dateConvention: '1900',
};
const close: (() => void)[] = [];
afterEach(() => {
  close.splice(0).forEach((stop) => stop());
  vi.resetAllMocks();
});
async function mountSheet(csv = false) {
  const name = csv ? 'orders.csv' : sample.name;
  call.mockImplementation(async (name, p) => {
    if (name === 'pickFiles') return [{ ...sample, name: second.sourceName, handle: 'second' }];
    if (name === 'runTool') {
      if (p.kind === 'sheet.summary') return csv ? { ...book, name: 'orders.csv', kind: 'csv' } : { ...book };
      if (p.kind === 'sheet.content')
        return csv
          ? {
              ...sheet,
              delimiter: ',',
              heading: 1,
              merged: [],
              rows: [
                { ...sheet.rows[1], row: 1 },
                { ...sheet.rows[2], row: 2 },
              ],
            }
          : sheet;
      if (p.kind === 'data.import') return { ...second, sheetName: p.params.options.sheet || second.sheetName };
      if (p.kind === 'data.paste') return { ...second, sourceKind: 'clipboard', availableSheets: [], sheetName: null };
      if (p.kind === 'data.reconcile')
        return {
          summary: {
            leftTotalRows: 1,
            rightTotalRows: 1,
            leftAccountedRows: 1,
            rightAccountedRows: 1,
            matched: 1,
            changed: 0,
            leftOnly: 0,
            rightOnly: 0,
            invalidLeftRows: 0,
            invalidRightRows: 0,
            ambiguousGroups: 0,
            ambiguousLeftRows: 0,
            ambiguousRightRows: 0,
            currencyTotals: [],
          },
          entries: [],
          warnings: [],
          version: 1,
          leftSource: sample.name,
          rightSource: second.sourceName,
          options: p.params.options,
        };
    }
    throw new Error('Unexpected request');
  });
  const w = mount(SpreadsheetStudio, {
    attachTo: document.body,
    props: { id: 'range', files: [{ ...sample, name }], initialLeft: null },
  });
  close.push(() => w.unmount());
  await flushPromises();
  const click = async (label: string) => {
    const button = w.findAll('button').find((b) => b.text().trim() === label || b.attributes('aria-label') === label);
    if (!button) throw new Error('Missing button ' + label);
    await button.trigger('click');
    await flushPromises();
  };
  return { w, click };
}
it('maps sorted and filtered cells back to source ids while excluding hidden columns and the heading', () => {
  const info = { name: 'Orders', rows: 20, columns: 4, hidden: false };
  const v = sheetView('s', sample, book, info, { ...sheet, hiddenColumns: [2] });
  v.order = [1, 2, 3, 12, 4, 10];
  v.selection = { firstRow: 3, lastRow: 5, firstColumn: 1, lastColumn: 2 };
  expect(chooseRange(v, false)).toMatchObject({ rows: [12, 4], columns: [1, 3], label: 'A3 to C4' });
  expect(chooseRange(v, true)).toMatchObject({ rows: [12, 4, 10], columns: [1, 3, 4] });
});
it('compares a selection with the second sheet of another workbook then returns without reloading or losing focus', async () => {
  const { w, click } = await mountSheet();
  const grid = w.get('[role=grid]');
  await click('Use row 3');
  await w.get('select[aria-label=Zoom]').setValue('120');
  await grid.trigger('keydown', { key: 'End', ctrlKey: true });
  await grid.trigger('keydown', { key: 'ArrowLeft', shiftKey: true });
  expect(w.get('.address').text()).toBe('A4:B4');
  await click('Compare');
  expect(w.get('aside').text()).toContain('A4 to B4');
  await click('Use these cells');
  expect(w.getComponent(DataStudio).props('initialLeft')).toMatchObject({
    sourceName: book.name,
    sheetName: 'Orders',
    headers: ['Order', 'Total'],
    availableSheets: [],
    rows: [{ sourceRow: 4, cells: ['000127', ''], formulas: [null, 'SUM(C4:D4)'], doubtful: [1] }],
  });
  expect(call.mock.calls.filter(([name]) => name === 'pickFiles')).toHaveLength(0);
  await click('Choose second file');
  await w.get('select[aria-label="Sheet"]').setValue('February');
  await flushPromises();
  await click('Match columns');
  await w.get('input[aria-label="Identifies a row, mapping 1"]').setValue(true);
  await click('Compare tables');
  const compare = call.mock.calls.find(([, p]) => p?.kind === 'data.reconcile');
  expect(compare?.[1].params.rightTable.sheetName).toBe('February');
  expect(compare?.[1].params.leftTable.rows[0].cells[0]).toBe('000127');
  expect(w.get('button[aria-label="3. Review"]').attributes('aria-selected')).toBe('true');
  await click('Back to sheet');
  expect(w.get('.address').text()).toBe('A4:B4');
  expect(w.get<HTMLSelectElement>('select[aria-label=Zoom]').element.value).toBe('120');
  expect(w.get('[role=grid]').element).toBe(grid.element);
  expect(document.activeElement).toBe(grid.element);
  expect(call.mock.calls.filter(([, p]) => p?.kind === 'sheet.content')).toHaveLength(1);
});
it('offers the visible table when the selection is above the heading, then accepts pasted cells without a file window', async () => {
  const { w, click } = await mountSheet();
  await click('Compare');
  expect(w.get('aside').text()).toContain('All visible cells');
  await click('Use these cells');
  expect(w.getComponent(DataStudio).props('initialLeft')?.rows).toHaveLength(1);
  await click('Paste cells into second table');
  await w.get('#pasted-cells').setValue('Order\tTotal\n000127\t50');
  await click('Use as second table');
  expect(w.get('button[aria-label="2. Match columns"]').attributes('disabled')).toBeUndefined();
  expect(call.mock.calls.some(([name]) => name === 'pickFiles')).toBe(false);
  await click('Back to sheet');
  expect(w.get('.address').text()).toBe('A1');
});

it('finds an order with leading zeros in a directly opened CSV without another picker', async () => {
  const { w } = await mountSheet(true);
  await w.get('[role=grid]').trigger('keydown', { key: 'f', ctrlKey: true });
  await w.get('input[type=search]').setValue('000127');
  await vi.waitFor(() => expect(w.get('.address').text()).toBe('A2'));
  expect(w.get<HTMLInputElement>('[aria-label="Value or formula"]').element.value).toBe('000127');
  expect(call.mock.calls.some(([name]) => name === 'pickFiles')).toBe(false);
});
it('keeps a filter and the selected cell after going back from Compare', async () => {
  const { w, click } = await mountSheet();
  await click('Use row 3');
  await click('Filter Order');
  await w.get('select[aria-label="Value"]').setValue('000127');
  await click('Apply filter');
  await w.get('[role=grid]').trigger('keydown', { key: 'ArrowDown' });
  await click('Compare');
  await click('Use these cells');
  expect(w.getComponent(DataStudio).props('initialLeft')?.headers).toEqual(['Order']);
  await click('Back to sheet');
  expect(w.get('.applied').text()).toContain('Order is 000127');
  expect(w.get('.address').text()).toBe('A4');
});
