import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import type { SheetContent } from '@/bindings/SheetContent';
import ReadingOptions from '@/spreadsheet/ReadingOptions.vue';
import { createEditor } from '@/spreadsheet/edit';
import { readingPreview, dropReading } from '@/spreadsheet/read';
import { sheetView } from '@/spreadsheet/view';
import { sheet } from './workspace-examples';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

function example(
  lines = [
    ['ID', 'Amount', 'Amount', 'Date', 'Version'],
    ['00123', '1.234,50', '2,345.60', '03/04/2026', '1.10'],
    ['9007199254740993', '12,50', '=A5', '31/02/2026', '1.20'],
  ],
) {
  const name = 'list.csv';
  const file = { name, handle: 'picked', revision: 'one', bytes: 234, info: null, error: null };
  const info = { name, hidden: false, rows: lines.length + 2, columns: lines[0]!.length };
  const data: SheetContent = {
    ...sheet,
    name,
    delimiter: ';',
    dateConvention: 'ymd',
    merged: [],
    heading: 3,
    rows: lines.map((line, i) => ({
      row: i + 3,
      cells: line.map((raw, j) => ({
        column: j + 1,
        raw,
        text: raw,
        look: 0,
        formula: null,
        doubtful: false,
        kind: 'text',
      })),
    })),
  };
  const view = sheetView('tab', file, { name, sheets: [info], kind: 'csv', notices: [] }, info, data);
  view.panel = 'read';
  return view;
}
const close: (() => void)[] = [];
afterEach(() => {
  close.splice(0).forEach((fn) => fn());
  dropReading('picked');
  call.mockReset();
});

it('previews both regional forms, dates and exact source addresses before one undoable edit', async () => {
  const view = example();
  view.order = [3, 5];
  const editor = createEditor(view);
  const w = mount(ReadingOptions, { props: { view, notices: [], applyImport: editor.restore } });
  close.push(() => w.unmount());
  expect(w.get('[aria-label="Column preview"]').text()).toContain('9007199254740993 (text)');
  await w.get('[aria-label="Numbers in this file"]').setValue('comma');
  await w.get('[aria-label="Column"]').setValue('3');
  await w.get('[aria-label="Read column as"]').setValue('point');
  expect(w.get('[aria-label="Column preview"]').text()).toContain('2345.60 (number)');
  await w.get('[aria-label="Column"]').setValue('4');
  await w.get('[aria-label="Read column as"]').setValue('dmy');
  const list = w.get('[aria-label="Changed values"]').text();
  for (const item of ['B4', '1.234,50', '1234.50', 'C4', '2345.60', 'D4', '2026-04-03', 'B5', '12.50'])
    expect(list).toContain(item);
  expect(list).not.toMatch(/00123|9007199254740993|=A5|1\.10|31\/02/);
  expect(w.text()).toContain('31/02/2026');
  expect(editor.count).toBe(0);
  expect(call).not.toHaveBeenCalled();
  call.mockResolvedValueOnce({ results: [] });
  await w.get('form').trigger('submit');
  await flushPromises();
  expect(editor.params().edits).toMatchObject([
    { row: 4, column: 2, kind: 'number', value: '1234.50' },
    { row: 4, column: 3, kind: 'number', value: '2345.60' },
    { row: 4, column: 4, kind: 'date', value: '2026-04-03' },
    { row: 5, column: 2, kind: 'number', value: '12.50' },
  ]);
  expect(view.cell(4, 2)).toMatchObject({ kind: 'number', raw: '1234.50' });
  expect(view.cell(5, 1)?.raw).toBe('9007199254740993');
  expect(view.cell(5, 3)?.formula).toBeNull();
  expect(w.emitted('applied')).toHaveLength(1);
  editor.undo();
  expect(editor.count).toBe(0);
  expect(view.cell(4, 2)?.raw).toBe('1.234,50');
});

it('leaves unsupported precision, leading zeroes, currency, signs and malformed groups as exact text', () => {
  const values = ['0001', '9007199254740993', '99999999999999,99', '-0,00', '€23,50', '1.20,50', '+001', '1e6', '=1+2'];
  const view = example([['Price'], ...values.map((v) => [v]), ['12,50']]);
  const result = readingPreview(view.sheet, 'keep', { 1: 'comma' });
  expect(result.changes.map((c) => c.edit)).toMatchObject([{ kind: 'number', value: '12.50' }]);
  expect(result.kept).toBe(values.length);
});

it('lists type-only changes, honours text overrides and does not guess a date', () => {
  const view = example([
    ['Code', 'Price', 'Date'],
    ['123', '12.50', '03/04/2026'],
  ]);
  view.sheet.rows[1]!.cells[0]!.kind = 'number';
  expect(readingPreview(view.sheet, 'keep', {}).changes).toEqual([]);
  expect(readingPreview(view.sheet, 'point', { 1: 'text' }).changes.map((c) => c.edit)).toMatchObject([
    { column: 1, kind: 'text', value: '123' },
    { column: 2, kind: 'number', value: '12.50' },
  ]);
  expect(readingPreview(view.sheet, 'keep', { 3: 'mdy' }).changes[0]?.edit.value).toBe('2026-03-04');
});

it('saves an explicit date even when the delimited reader already recognised its ISO spelling', async () => {
  const view = example([['Date'], ['2026-04-03']]);
  view.sheet.rows[1]!.cells[0]!.kind = 'date';
  expect(readingPreview(view.sheet, 'comma', {}).changes).toEqual([]);
  const changes = readingPreview(view.sheet, 'keep', { 1: 'ymd' }).changes;
  const editor = createEditor(view);
  call.mockResolvedValueOnce({ results: [] });
  await editor.restore(changes.map(({ edit }) => edit));
  expect(editor.params().edits).toEqual([{ row: 4, column: 1, kind: 'date', value: '2026-04-03' }]);
});

it('carries recorded column exceptions through a fresh read that keeps every heading', async () => {
  const first = example();
  const w = mount(ReadingOptions, { props: { view: first, notices: [] } });
  close.push(() => w.unmount());
  await w.get('[aria-label="Numbers in this file"]').setValue('comma');
  await w.get('[aria-label="Column"]').setValue('4');
  await w.get('[aria-label="Read column as"]').setValue('dmy');
  w.unmount();
  close.pop();
  // The same file is read again with another separator. Every column keeps its heading.
  const again = example([
    ['ID', 'Amount', 'Amount', 'Date', 'Version'],
    ['1', '2', '3', '03/04/2026', '1.10'],
  ]);
  const fresh = mount(ReadingOptions, { props: { view: again, notices: [] } });
  close.push(() => fresh.unmount());
  const value = (label: string) => (fresh.get<HTMLSelectElement>(`[aria-label="${label}"]`).element.value);
  expect(value('Numbers in this file')).toBe('comma');
  expect(value('Column')).toBe('4');
  expect(fresh.get('[aria-label="Column"]').text()).toContain('Custom');
  expect(value('Read column as')).toBe('dmy');
  expect(fresh.get('[role=status]').text()).toContain('changed');
});

it('drops recorded column exceptions when a heading changes or a column is gone', async () => {
  const first = example();
  const w = mount(ReadingOptions, { props: { view: first, notices: [] } });
  close.push(() => w.unmount());
  await w.get('[aria-label="Numbers in this file"]').setValue('comma');
  await w.get('[aria-label="Column"]').setValue('4');
  await w.get('[aria-label="Read column as"]').setValue('dmy');
  w.unmount();
  close.pop();
  const changed = example([
    ['ID', 'Total', 'Amount', 'When', 'Version'],
    ['1', '2', '3', '03/04/2026', '1.10'],
  ]);
  const fresh = mount(ReadingOptions, { props: { view: changed, notices: [] } });
  close.push(() => fresh.unmount());
  expect(fresh.get<HTMLSelectElement>('[aria-label="Numbers in this file"]').element.value).toBe('keep');
  await fresh.get('[aria-label="Column"]').setValue('4');
  expect(fresh.get<HTMLSelectElement>('[aria-label="Read column as"]').element.value).toBe('file');
  fresh.unmount();
  close.pop();
  const shorter = example([
    ['ID', 'Amount', 'Amount'],
    ['1', '2', '3'],
  ]);
  const last = mount(ReadingOptions, { props: { view: shorter, notices: [] } });
  close.push(() => last.unmount());
  expect(last.get<HTMLSelectElement>('[aria-label="Numbers in this file"]').element.value).toBe('keep');
});

it('never applies old column positions after a separator change or a failed check', async () => {
  const view = example();
  const applyImport = vi.fn().mockRejectedValue(new Error('Choose fewer cells.'));
  const w = mount(ReadingOptions, { props: { view, notices: [], applyImport } });
  close.push(() => w.unmount());
  await w.get('[aria-label="Numbers in this file"]').setValue('comma');
  await w.get('form').trigger('submit');
  await flushPromises();
  expect(w.get('[role=alert]').text()).toContain('Choose fewer cells.');
  expect(view.panel).toBe('read');
  await w.get('[aria-label="Separator"]').setValue('|');
  expect(w.find('[aria-label="Changed values"]').exists()).toBe(false);
  await w.get('form').trigger('submit');
  expect(applyImport).toHaveBeenCalledTimes(1);
  expect(w.emitted('read')?.[0]?.[0]).toMatchObject({ delimiter: '|', headerRow: 2 });
  expect(w.emitted('applied')).toBeUndefined();
});

it('pages all changes and cancels without editing any rows', async () => {
  const view = example([['Price'], ...Array.from({ length: 21 }, () => ['1\u202f234,56'])]);
  const applyImport = vi.fn();
  const w = mount(ReadingOptions, { props: { view, notices: [], applyImport } });
  close.push(() => w.unmount());
  await w.get('[aria-label="Read column as"]').setValue('spaceComma');
  expect(w.get('[aria-label="Changed values"]').findAll('li')).toHaveLength(20);
  await w
    .findAll('button')
    .find((button) => button.text() === 'Next')!
    .trigger('click');
  const last = w.get('[aria-label="Changed values"]').text();
  expect(last).toContain('A24');
  expect(last).toContain('1234.56');
  await w.get('aside').trigger('keydown', { key: 'Escape' });
  expect(view.panel).toBeNull();
  expect(applyImport).not.toHaveBeenCalled();
});

it('refuses the entire import when it exceeds the checked edit limit', async () => {
  const view = example([['Price'], ...Array.from({ length: 10001 }, () => ['12,50'])]);
  const applyImport = vi.fn();
  const w = mount(ReadingOptions, { props: { view, notices: [], applyImport } });
  close.push(() => w.unmount());
  await w.get('[aria-label="Read column as"]').setValue('comma');
  expect(w.get('[role=alert]').text()).toContain('More than 10,000 changes');
  await w.get('form').trigger('submit');
  expect(applyImport).not.toHaveBeenCalled();
  expect(view.panel).toBe('read');
});
