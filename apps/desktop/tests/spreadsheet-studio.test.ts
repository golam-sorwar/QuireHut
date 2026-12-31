import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { recoveredReviews } from '@/lib/store';
import { defaultImportOptions, type DataTable, type RecoveredReview } from '@/lib/data';
import LargeWorkbook from '@/spreadsheet/LargeWorkbook.vue';
import SpreadsheetStudio from '@/views/SpreadsheetStudio.vue';
import { book, sheet } from './workspace-examples';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
vi.mock('@/notes/jump', async (real) => {
  const mod = await real<typeof import('@/notes/jump')>();
  return {
    ...mod,
    usePlace: (handle: () => string | undefined, arrive: (p: unknown) => void) => {
      if (handle() !== 'linked-test') return mod.usePlace(handle, arrive);
      arrive({ sheet: 'Archive', cells: 'A1' });
      return { value: true };
    },
  };
});
const opened: OpenedFile = { handle: 'picked', revision: 'one', name: book.name, bytes: 1024, info: null, error: null };
const table: DataTable = {
  sourceKind: 'clipboard',
  sourceName: 'clipboard',
  headers: ['Order'],
  columns: [],
  rows: [{ sourceRow: 2, cells: ['000127'] }],
  sheetName: null,
  availableSheets: [],
  delimiter: '\t',
  dateConvention: 'ymd',
  encoding: 'utf-8',
  warnings: [],
};
const plain = { ...sheet, heading: 1, merged: [] };
const calls = (kind: string) => call.mock.calls.filter(([name, p]) => name === 'runTool' && p.kind === kind);
const clean: Array<() => void> = [];
function screen(files: OpenedFile[] = [opened], initialLeft: DataTable | null = null) {
  const w = mount(SpreadsheetStudio, {
    attachTo: document.body,
    props: { id: 'sheet-tab', files, initialLeft },
    global: { stubs: { DataStudio: { props: ['files', 'initialLeft'], template: '<div class="compare">Compare tables</div>' } } },
  });
  clean.push(() => w.unmount());
  const press = async (label: string) => {
    await w
      .findAll('button')
      .find((b) => b.text().trim() === label || b.attributes('aria-label') === label)!
      .trigger('click');
    await flushPromises();
  };
  const key = (key: string, opts = {}) => w.get('[role=grid]').trigger('keydown', { key, ...opts });
  return { w, key, press };
}
beforeEach(() => {
  call.mockReset().mockImplementation(async (name, p) => {
    if (name === 'pickFiles') return [opened];
    if (name === 'runTool') {
      if (p.kind === 'sheet.summary') return book;
      if (p.kind === 'sheet.content') return p.params.sheet === 'Archive' ? { ...plain, name: 'Archive', rows: [] } : sheet;
      if (p.kind === 'data.paste') return table;
    }
    throw new Error('Unexpected request');
  });
});
afterEach(() => {
  clean.splice(0).forEach((f) => f());
  recoveredReviews.delete('sheet-tab');
});
describe('Spreadsheet Studio', () => {
  it.each(['Archive.ODS', 'Reports.Xlsm'])(
    'allows %s through the Studio picker and opens it with the table reader',
    async (name) => {
      call.mockImplementation(async (command, p) => {
        if (command === 'pickFiles') return [{ ...opened, name, bytes: 900000 }];
        if (p.kind === 'table.preview') return new Promise(() => {});
      });
      const { press } = screen([]);
      await press('Open spreadsheet');
      expect(call).toHaveBeenCalledWith(
        'pickFiles',
        expect.objectContaining({ many: false, only: ['xlsx', 'xlsm', 'ods', 'csv', 'tsv'] }),
      );
      expect(calls('table.preview')[0]?.[1]).toMatchObject({ handles: ['picked'] });
      expect(calls('sheet.summary')).toHaveLength(0);
    },
  );
  it('uses the same windowed reader for a tiny macro-enabled workbook without running macros', async () => {
    const { press } = screen([]);
    call.mockResolvedValueOnce([{ ...opened, name: 'Reports.xlsm', bytes: 1024 }]);
    await press('Open spreadsheet');
    expect(calls('sheet.summary')).toHaveLength(0);
    expect(calls('table.preview')).toHaveLength(1);
  });
  it.each([
    { ...opened, name: 'Reports.xlsm.exe' },
    { ...opened, name: 'Reports.ods', handle: '' },
    { ...opened, name: 'Reports.xlsx', bytes: 900000, error: { code: 'permissionDenied' } },
  ])('does not send an unsupported or unreadable selection to the worker', async (file) => {
    call.mockResolvedValueOnce([file]);
    const { w, press } = screen([]);
    await press('Open spreadsheet');
    expect(call).toHaveBeenCalledTimes(1);
    expect(w.text()).toContain('Choose another');
  });
  it('does not open a second reader in the background when starting a comparison', async () => {
    const large = { ...opened, bytes: 900000 };
    screen([large, opened]);
    screen([large], table);
    recoveredReviews.set('sheet-tab', {} as RecoveredReview);
    screen([large]);
    await flushPromises();
    expect(call).not.toHaveBeenCalled();
  });
  it('starts without a picker and sends only the chosen handle for the summary and first sheet', async () => {
    const { w, press } = screen([]);
    expect(w.text()).toContain("See what's in your sheet");
    expect(w.text()).toContain('New spreadsheet');
    expect(call).not.toHaveBeenCalled();
    await press('Open spreadsheet');
    expect(calls('sheet.summary')[0]?.[1]).toMatchObject({ handles: ['picked'], params: { options: {} } });
    expect(calls('sheet.content')[0]?.[1]).toMatchObject({ handles: ['picked'], params: { sheet: 'Orders' } });
    expect(w.get('h1').text()).toBe('orders.xlsx');
    expect(w.get('[role=grid]').attributes('aria-readonly')).toBe('true');
    expect(w.text()).toContain('Read only');
    expect(w.text()).toContain('000127');
    expect(w.text()).toContain('Hidden');
    expect(w.find('[role=row][aria-rowindex="3"]').text()).toBe('2');
    expect(w.get('[role=columnheader][aria-colindex="2"]').attributes('style')).toContain('134px');
    expect(w.find('aside').exists()).toBe(false);
  });
  it('keeps content visible while asking about the heading and never invents a result for a formula', async () => {
    const { w, press, key } = screen();
    await flushPromises();
    expect(w.text()).toContain('Row 3 looks like the heading.');
    await press('Use row 3');
    expect(w.text()).not.toContain('Row 3 looks like the heading.');
    await key('End', { ctrlKey: true });
    expect(w.text()).toContain('B4');
    expect(w.get<HTMLTextAreaElement>('[aria-label="Value or formula"]').element.value).toBe('=SUM(C4:D4)');
    expect(w.text()).toContain('This formula has no saved result.');
    expect(w.get('[role=row][aria-rowindex="5"] [aria-colindex="3"]').text()).toBe('');
  });
  it('preserves line breaks in the full value of a quoted cell', async () => {
    const value = 'Bring a pen.\nMeet in the hall.';
    call.mockResolvedValueOnce({ ...book, name: 'orders.csv', kind: 'csv' }).mockResolvedValueOnce({
      ...plain,
      delimiter: ',',
      rows: [
        { row: 1, cells: [{ ...sheet.rows[0]!.cells[0]!, text: 'Notes' }] },
        { row: 2, cells: [{ ...sheet.rows[0]!.cells[0]!, text: value, raw: value }] },
        { row: 4, cells: [{ ...sheet.rows[0]!.cells[0]!, text: 'Next order' }] },
      ],
    });
    const { w, key } = screen([{ ...opened, name: 'orders.csv' }]);
    await flushPromises();
    await key('ArrowDown');
    const full = w.get<HTMLTextAreaElement>('textarea[aria-label="Value or formula"]');
    expect(full.element.value).toBe(value);
    expect(full.element.readOnly).toBe(true);
    expect(Number(full.element.rows)).toBe(2);
    await key('ArrowDown');
    expect(w.get('.address').text()).toBe('A4');
    expect(full.element.value).toBe('Next order');
    expect(Number(full.element.rows)).toBe(1);
  });
  it('marks a shared formula with no expression and no saved result but still shows a saved zero', async () => {
    const formula = { ...sheet.rows[2]!.cells[1]!, formula: '' };
    call.mockResolvedValueOnce(book).mockResolvedValueOnce({
      ...plain,
      rows: [
        { row: 1, cells: [{ ...sheet.rows[0]!.cells[0]!, text: 'Total' }] },
        { row: 3, cells: [{ ...formula, text: '0', raw: '0', doubtful: false }] },
        { row: 4, cells: [formula] },
      ],
    });
    const { w, key } = screen();
    await flushPromises();
    await key('End', { ctrlKey: true });
    expect(w.get('.address').text()).toBe('B4');
    expect(w.get<HTMLTextAreaElement>('[aria-label="Value or formula"]').element.value).toBe('');
    expect(w.text()).toContain('This formula has no saved result.');
    await key('ArrowUp');
    expect(w.get<HTMLTextAreaElement>('[aria-label="Value or formula"]').element.value).toBe('0');
    expect(w.text()).not.toContain('This formula has no saved result.');
  });
  it('stores the active sheet, zoom and position when switching tabs and revisiting a hidden sheet', async () => {
    const { w, press, key } = screen();
    await flushPromises();
    await press('Use row 3');
    await key('End', { ctrlKey: true });
    await w.get('select[aria-label=Zoom]').setValue('120');
    await w.get('[role="tab"][aria-label="Archive, Hidden"]').trigger('click');
    await flushPromises();
    expect(w.text()).toContain('This sheet is empty.');
    await press('Orders');
    expect(w.text()).toContain('B4');
    expect(w.get<HTMLSelectElement>('select[aria-label=Zoom]').element.value).toBe('120');
    expect(w.text()).not.toContain('Row 3 looks like the heading.');
    (w.element as HTMLElement).style.display = 'none';
    await nextTick();
    (w.element as HTMLElement).style.display = '';
    await nextTick();
    expect(w.text()).toContain('B4');
    expect(calls('sheet.summary')).toHaveLength(1);
  });
  it('asks before reading ambiguous separated text again, and restores focus on Escape', async () => {
    const csv = { ...book, name: 'orders.csv', kind: 'csv' };
    call.mockResolvedValueOnce(csv).mockResolvedValueOnce({ ...plain, delimiter: ';', notices: ['Check the separator.'] });
    const { w, press } = screen([{ ...opened, name: 'orders.csv' }]);
    await flushPromises();
    expect(w.get('aside').text()).toContain('How was this read?');
    await w.get('[aria-label=Separator]').setValue(',');
    await w.get('[aria-label=Encoding]').setValue('windows-1252');
    await w.get('[aria-label="Date order"]').setValue('dmy');
    expect(calls('sheet.content')).toHaveLength(1);
    await press('Read again');
    expect(calls('sheet.content').at(-1)?.[1].params.options).toMatchObject({
      delimiter: ',',
      encoding: 'windows-1252',
      dateConvention: 'dmy',
    });
    const button = w.get<HTMLButtonElement>('[aria-label="How was this read?"]');
    button.element.focus();
    await button.trigger('click');
    await w.get('aside').trigger('keydown', { key: 'Escape' });
    await nextTick();
    expect(document.activeElement).toBe(button.element);
  });
  it('shows original addresses on sparse or hidden rows and counts only visible numbers in the selection', async () => {
    call.mockResolvedValueOnce({ ...book, sheets: [{ ...book.sheets[0], rows: 300000, columns: 3 }] }).mockResolvedValueOnce({
      ...plain,
      hiddenRows: [2],
      hiddenColumns: [2],
      rows: [
        { row: 1, cells: [] },
        ...['2.35', '3.15'].map((raw, i) => ({
          row: i + 299999,
          cells: [{ ...sheet.rows[2]!.cells[0], column: 3, text: raw, raw, kind: 'number' }],
        })),
      ],
    });
    const { w, key } = screen();
    await flushPromises();
    await key('End', { ctrlKey: true });
    await key('ArrowUp', { shiftKey: true });
    expect(w.text()).toContain('C300000');
    expect(w.text()).toContain('Sum 5.50');
    expect(w.text()).toContain('Average 2.75');
    expect(w.text()).toContain('Count 2');
    expect(w.findAll('[role=gridcell]').length).toBeLessThan(100);
  });
  it('follows keyboard focus when a different sheet has loaded', async () => {
    const { w } = screen();
    await flushPromises();
    const tab = w.get<HTMLButtonElement>('[role=tab][aria-selected=true]');
    tab.element.focus();
    await tab.trigger('keydown', { key: 'ArrowRight' });
    await flushPromises();
    expect(document.activeElement).toBe(w.get('[role=tab][aria-selected=true]').element);
    expect(document.activeElement?.textContent).toContain('Archive');
  });
  it('can select every cell in a sparse sheet without scanning its entire bounding box', async () => {
    const { sheetView, totals } = await import('@/spreadsheet/view');
    const info = { name: 'Orders', rows: 4000, columns: 8000, hidden: false };
    const view = sheetView('s', opened, book, info, sheet);
    view.selection = { firstRow: 1, firstColumn: 1, lastRow: 4000, lastColumn: 8000 };
    const original = view.cell;
    let reads = 0;
    view.cell = (r, c) => {
      if (++reads > 100) throw new Error('too many empty reads');
      return original(r, c);
    };
    expect(totals(view)).toMatchObject({ count: 4 });
  });
  it('keeps new separators and both UTF-16 byte orders available without an unsupported encoding', async () => {
    call
      .mockResolvedValueOnce({ ...book, kind: 'csv' })
      .mockResolvedValueOnce({ ...plain, delimiter: ';', encoding: 'utf-16le' });
    const { w } = screen([{ ...opened, name: 'orders.csv' }]);
    await flushPromises();
    await w.get('[aria-label="How was this read?"]').trigger('click');
    const encoding = w.get<HTMLSelectElement>('[aria-label=Encoding]');
    expect(encoding.element.value).toBe('utf-16le');
    expect(encoding.findAll('option').map((o) => o.attributes('value'))).toContain('utf-16be');
  });
  it('counts CSV records without making a row for a quoted line break and preserves source labels', async () => {
    const csv = { ...book, name: 'campus.csv', kind: 'csv' };
    call
      .mockResolvedValueOnce(csv)
      .mockResolvedValueOnce({ ...plain, delimiter: ',', rows: [plain.rows[0], { ...plain.rows[1], row: 2 }, plain.rows[2]] });
    const { w } = screen([{ ...opened, name: 'campus.csv' }]);
    await flushPromises();
    expect(w.get('.status-bar').text()).toContain('2 rows');
    // The empty rows after the last one go on with its number, and are no records.
    const numbers = w.findAll('[role=rowheader]').map((header) => header.text());
    expect(numbers.slice(0, 5)).toEqual(['1', '2', '4', '5', '6']);
  });
  it('rejects late replies from a previous sheet', async () => {
    let release!: (sheet: unknown) => void;
    call
      .mockResolvedValueOnce({ ...book, sheets: [...book.sheets, { ...book.sheets[0], name: 'Latest', hidden: true }] })
      .mockResolvedValueOnce(plain)
      .mockResolvedValueOnce(null) // No recovery draft for the first sheet.
      .mockReturnValueOnce(new Promise((resolve) => (release = resolve)))
      .mockResolvedValueOnce({ ...plain, name: 'Latest' });
    const { w } = screen();
    await flushPromises();
    await w.get('[aria-label="Archive, Hidden"]').trigger('click');
    await w.get('[aria-label="Latest, Hidden"]').trigger('click');
    await flushPromises();
    release({ ...sheet, name: 'Archive' });
    await flushPromises();
    expect(w.get('[role=grid]').attributes('aria-label')).toBe('Latest');
  });
  it('keeps an edit started while another sheet was being read', async () => {
    const { w, key } = screen();
    await flushPromises();
    let release!: (value: unknown) => void;
    call.mockReturnValueOnce(new Promise((resolve) => (release = resolve)));
    await w.get('[aria-label="Archive, Hidden"]').trigger('click');
    await key('End', { ctrlKey: true });
    await key('ArrowLeft');
    await key('X');
    const line = () => w.get<HTMLTextAreaElement>('[aria-label="Value or formula"]').element.value;
    expect(line()).toBe('X');
    release({ ...plain, name: 'Archive' });
    await flushPromises();
    expect(w.get('[role=grid]').attributes('aria-label')).toBe('Orders');
    expect(line()).toBe('X');
    expect(w.text()).toContain('Unsaved changes');
  });
  it('keeps the drilled row under the draft until the edit is finished', async () => {
    call.mockResolvedValueOnce(book).mockResolvedValueOnce(plain).mockResolvedValueOnce(null);
    const { w, press, key } = screen();
    await flushPromises();
    call.mockResolvedValueOnce({
      count: 1,
      skipped: 0,
      columns: ['A'],
      rows: [{ label: 'Paid', values: [42], total: 42 }],
      totals: [42],
      total: 42,
    });
    await press('Summary');
    call.mockResolvedValueOnce({ matches: [2] });
    await press('42');
    await key('ArrowDown');
    await key('X');
    expect(w.get('.address').text()).toBe('A4');
    const back = () =>
      w.findAll('button').find((b) => b.attributes('aria-label') === 'Back to summary' || b.text().trim() === 'Back to summary')!;
    expect(back().attributes('disabled')).toBeDefined();
    await press('Apply');
    expect(back().attributes('disabled')).toBeUndefined();
    await press('Back to summary');
    expect(w.findAll('[role=gridcell]').map((cell) => cell.text())).toContain('X');
  });
  it('keeps pasted cells in the worker import and preserves leading zeros', async () => {
    const { w, press } = screen([]);
    await press('Paste cells');
    await w.get('textarea').setValue('Order\n000127');
    await press('Show cells');
    expect(calls('data.paste')[0]?.[1]).toMatchObject({ handles: [], params: { text: 'Order\n000127' } });
    expect(w.get('[role=grid]').text()).toContain('000127');
  });
  it('routes old comparisons, reviewed cells, multiple files and the explicit comparison action directly to Compare', async () => {
    expect(screen([opened], table).w.find('.compare').exists()).toBe(true);
    expect(screen([opened, opened]).w.find('.compare').exists()).toBe(true);
    const { w, press } = screen([]);
    await press('Compare two files');
    expect(w.find('.compare').exists()).toBe(true);
    recoveredReviews.set('sheet-tab', {} as RecoveredReview);
    expect(screen([]).w.find('.compare').exists()).toBe(true);
    expect(call).not.toHaveBeenCalled();
  });
  it('reports loading and failure and can retry the same file', async () => {
    let decline!: (reason: unknown) => void;
    call.mockReturnValueOnce(new Promise((_, no) => (decline = no)));
    const { w, press } = screen();
    await nextTick();
    expect(w.text()).toContain('Reading orders.xlsx');
    decline({ code: 'damaged', detail: 'sheet' });
    await flushPromises();
    expect(w.get('[role=alert]').text()).toContain('damaged');
    expect(w.get('[role=alert]').text()).not.toContain('PDF');
    await press('Try again');
    expect(w.text()).toContain('000127');
  });
  it('can open another sheet if the first is too large even as a plain table', async () => {
    call
      .mockResolvedValueOnce(book)
      .mockRejectedValueOnce({ code: 'invalidRequest', detail: 'Open the plain table.' })
      .mockRejectedValueOnce({ code: 'invalidRequest', detail: 'too many cells' });
    const { w, press } = screen();
    await flushPromises();
    expect(w.get('[role=alert]').text()).toContain('Split it, or open one sheet.');
    expect(w.get('select[aria-label="Choose another sheet"]').text()).toContain('Archive · Hidden');
    await press('Open sheet');
    expect(w.get('[role=tab][aria-selected=true]').text()).toContain('Archive');
    expect(calls('sheet.summary')).toHaveLength(1);
    expect(calls('sheet.content').at(-1)?.[1].params.sheet).toBe('Archive');
    expect(call.mock.calls.some(([name]) => name === 'pickFiles')).toBe(false);
  });
  it('explains a hard size limit and keeps hidden gaps when falling back without formatting', async () => {
    call.mockRejectedValueOnce({ code: 'invalidRequest', detail: 'too many cells' });
    const { w } = screen();
    await flushPromises();
    expect(w.text()).toContain('This file has more cells than QuireHut can show. Split it, or open one sheet.');
    call
      .mockResolvedValueOnce({
        ...book,
        notices: ['Check pictures in the original file.'],
        sheets: [{ ...book.sheets[0], columns: 3, rows: 6 }],
      })
      .mockRejectedValueOnce({ code: 'invalidRequest', detail: 'Open the plain table.' })
      .mockResolvedValueOnce({
        ...table,
        sourceKind: 'xlsx',
        heading: 3,
        hiddenRows: [5],
        hiddenColumns: [2],
        headers: ['Order', 'Units'],
        rows: [
          { sourceRow: 4, cells: ['000127', '1'] },
          { sourceRow: 6, cells: ['000129', '3'] },
        ],
      });
    const plainScreen = screen();
    await flushPromises();
    expect(calls('sheet.plain')[0]?.[1]).toMatchObject({ handles: ['picked'], params: { sheet: 'Orders', options: {} } });
    expect(calls('data.import')).toHaveLength(0);
    expect(plainScreen.w.text()).toContain('000127');
    expect(plainScreen.w.text()).toContain('without formatting');
    expect(plainScreen.w.text()).toContain('Hidden rows and columns are omitted.');
    expect(plainScreen.w.findAll('[role=rowheader]').map((h) => h.text())).toEqual(['3', '4', '6']);
    expect(plainScreen.w.findAll('[role=columnheader]').map((h) => h.text())).toEqual(['', 'A', 'C']);
    await plainScreen.key('End', { ctrlKey: true });
    expect(plainScreen.w.get('.address').text()).toBe('C6');
    expect(plainScreen.w.get<HTMLTextAreaElement>('[aria-label="Value or formula"]').element.value).toBe('3');
    await plainScreen.press('Save a copy');
    expect(plainScreen.w.get('aside').text()).toContain('All rows (2)');
  });
});

it.each([1024, 524287, 524288, 90000000])('uses one worker viewport for ordinary workbook files of %i bytes', async (bytes) => {
  call.mockResolvedValueOnce({ ...book, windowed: true });
  const { w } = screen([{ ...opened, bytes }]);
  await flushPromises();
  expect(calls('table.preview')).toHaveLength(1);
  expect(calls('sheet.content')).toHaveLength(0);
  expect(w.text()).not.toContain('Edit cells');
});

it('opens the reading choices of a text file from the windowed screen', async () => {
  call.mockResolvedValueOnce({ ...book, windowed: true });
  const { w } = screen([{ ...opened, name: 'orders.csv' }]);
  await flushPromises();
  expect(calls('sheet.content')).toHaveLength(0);
  const options = { ...defaultImportOptions(), headerRow: 0 };
  w.getComponent(LargeWorkbook).vm.$emit('read', 'Orders', options);
  await flushPromises();
  expect(calls('sheet.summary').at(-1)?.[1].params).toEqual({ options, windowed: false });
  expect(w.findComponent(LargeWorkbook).exists()).toBe(false);
  expect(w.get('aside').text()).toContain('How was this read?');
});

it('uses the windowed reader when following a saved link into a named worksheet', async () => {
  call.mockImplementation(async (_, p) => {
    if (p.kind === 'sheet.summary') return { ...book, windowed: true };
    if (p.kind === 'table.preview') return new Promise(() => {});
  });
  screen([{ ...opened, handle: 'linked-test' }]);
  await flushPromises();
  expect(calls('sheet.summary')[0]?.[1].params.windowed).toBe(true);
  expect(calls('table.preview')[0]?.[1].params.sheet).toBe('Archive');
  expect(calls('sheet.content')).toHaveLength(0);
});

it('inserts a row immediately from the Insert menu inside Spreadsheet Studio', async () => {
  const { w, press } = screen();
  await flushPromises();
  const initialRows = Number(w.get('[role=grid]').attributes('aria-rowcount'));
  await press('Insert');
  await press('Insert row above');
  expect(Number(w.get('[role=grid]').attributes('aria-rowcount'))).toBe(initialRows + 1);
  await press('Undo');
  expect(Number(w.get('[role=grid]').attributes('aria-rowcount'))).toBe(initialRows);
});

it('opens Compare mode with the right-file prompt when handed off with compare: true', async () => {
  call.mockImplementation(async (_cmd, p) => {
    if (p?.kind === 'data.import') {
      return {
        ...table,
        sourceKind: 'xlsx',
        sourceName: opened.name,
      };
    }
    return undefined;
  });
  const w = mount(SpreadsheetStudio, {
    attachTo: document.body,
    props: { id: 'compare-handoff', files: [opened], initialLeft: null, compare: true },
  });
  try {
    await flushPromises();
    expect(calls('sheet.summary')).toHaveLength(0);
    expect(calls('data.import')).toHaveLength(1);
    expect(w.text()).toContain('Compare tables');
    expect(w.text()).toContain('Choose a right file to compare with this table.');
  } finally {
    w.unmount();
  }
});
