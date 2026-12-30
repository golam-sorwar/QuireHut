import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import type { DataTable, TransformStep } from '@/lib/data';
import Clean from '@/spreadsheet/clean.vue';
import Save from '@/spreadsheet/save.vue';
import ReadingOptions from '@/spreadsheet/ReadingOptions.vue';
import { changes, actionSteps } from '@/spreadsheet/clean';
import { sheetTable } from '@/spreadsheet/save';
import { plainSheet, sheetView } from '@/spreadsheet/view';
import { book, sheet } from './workspace-examples';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const source = { handle: 'source', name: 'orders.xlsx', revision: 'one', bytes: 1000, info: null, error: null };

function example() {
  const cells = (row: number, ...texts: string[]) => ({
    row,
    cells: texts.map((text, i) => ({
      text,
      raw: text,
      kind: 'text' as const,
      column: i + 1,
      look: 0,
      doubtful: false,
      formula: null,
    })),
  });
  return sheetView(
    'sheet-tab',
    source,
    { ...book },
    { ...book.sheets[0]!, rows: 7 },
    {
      ...sheet,
      rows: [
        cells(1, 'Title'),
        cells(3, 'Order', 'Customer'),
        cells(4, '000127', '  Alex   Bell '),
        cells(5, '000127', 'Alex Bell'),
        cells(6, '000128', '=2+2'),
        cells(7, '000129', 'Aster'),
      ],
    },
  );
}
const opened: Array<() => void> = [];
function screen(panel: 'clean' | 'save') {
  const view = example();
  view.panel = panel;
  const w = mount(panel === 'clean' ? Clean : Save, { props: { view }, attachTo: document.body });
  opened.push(() => w.unmount());
  const press = async (text: string) => {
    const btn = w.findAll('button').find((b) => b.text() === text);
    expect(btn, text).toBeTruthy();
    await btn!.trigger('click');
    await flushPromises();
  };
  return { view, w, press };
}
const steps: TransformStep[] = [{ op: 'remove-duplicates', columns: ['Order'], keepLast: false }];
const requests = (kind: string) => call.mock.calls.filter(([name, p]) => name === 'runTool' && p.kind === kind).map(([, p]) => p);
beforeEach(() => {
  call.mockReset().mockImplementation(async (name, p) => {
    if (name === 'pickSave') return { grant: 'copy' };
    if (name === 'pickFiles') return [{ ...source, handle: 'profile' }];
    if (name === 'runTool') {
      if (p.kind === 'data.transform') {
        const before = p.params.table as DataTable;
        let rows = before.rows;
        for (const step of p.params.steps as TransformStep[]) {
          if (step.op === 'remove-duplicates') rows = rows.filter((r) => r.sourceRow !== 5);
          if (step.op === 'find-replace')
            rows = rows.map((r) => ({ ...r, cells: r.cells.map((c) => c.trim().replace(/ +/g, ' ')) }));
        }
        return { ...before, rows };
      }
      if (p.kind === 'data.loadProfile') return { version: 1, steps };
      if (p.kind === 'data.saveProfile' || p.kind === 'sheet.export') return { bytes: 24 };
    }
    throw new Error('Unexpected request');
  });
});
afterEach(() => opened.splice(0).forEach((f) => f()));
describe('Spreadsheet cleaning', () => {
  it('sends each action to the original transform engine in the version one format', () => {
    const draft = {
      column: 'Customer',
      second: 'Order',
      target: 'Joined',
      split: 'First, Last',
      delimiter: ' ',
      separator: ' / ',
      find: 'old',
      replace: 'new',
      caseSensitive: false,
      date: 'dmy',
      country: '+353',
      keepLast: false,
    };
    for (const op of [
      'remove-duplicates',
      'split-column',
      'merge-columns',
      'normalize-date',
      'normalize-phone',
      'find-replace',
    ] as const) {
      expect(actionSteps({ ...draft, op })[0]?.op).toBe(op);
    }
    const trim = actionSteps({ ...draft, op: 'spaces' })[0]!;
    expect(trim).toMatchObject({ op: 'find-replace', regex: true, column: 'Customer' });
    if (trim.op !== 'find-replace') throw Error();
    expect('  Alex    Bell '.replace(new RegExp(trim.find, 'g'), trim.replace)).toBe('Alex Bell');
  });
  it('marks affected source cells before applying and undoes each change', async () => {
    const { w, view, press } = screen('clean');
    await w.get('[aria-label="Action"]').setValue('spaces');
    await w.get('[aria-label="Column"]').setValue('Customer');
    await press('Preview changes');
    expect(view.mark?.(4, 2)).toBe(true);
    expect(view.mark?.(4, 1)).toBe(false);
    expect(view.text(4, 2)).toBe('  Alex   Bell ');
    await press('Apply 1 change');
    expect(view.mark).toBeNull();
    expect(view.text(4, 2)).toBe('Alex Bell');
    await press('Load steps');
    expect(view.mark?.(5, 1)).toBe(true);
    expect(view.mark?.(4, 1)).toBe(false);
    await press('Apply 1 change');
    expect(view.allRows).toEqual([3, 4, 6, 7]);
    await press('Save steps');
    expect(requests('data.saveProfile')[0]).toMatchObject({
      handles: ['source'],
      saveGrant: 'copy',
      params: { profile: { version: 1, steps: [{ op: 'find-replace' }, steps[0]] } },
    });
    await press('Undo');
    expect(view.allRows).toEqual([3, 4, 5, 6, 7]);
    expect(view.text(4, 2)).toBe('Alex Bell');
    await press('Undo');
    expect(view.text(4, 2)).toBe('  Alex   Bell ');
    expect(view.table).toBeNull();
  });
  it('shows the saved steps and their changes again when the panel reopens', async () => {
    const { view, w, press } = screen('clean');
    await w.get('[aria-label="Action"]').setValue('spaces');
    await w.get('[aria-label="Column"]').setValue('Customer');
    await press('Preview changes');
    await press('Apply 1 change');
    expect(view.text(4, 2)).toBe('Alex Bell');
    expect(view.mark).toBeNull();
    const again = mount(Clean, { props: { view }, attachTo: document.body });
    opened.push(() => again.unmount());
    await nextTick();
    await flushPromises();
    expect(again.text()).toContain('1 row changed.');
    expect(view.mark?.(4, 2)).toBe(true);
    expect(view.preview?.(4, 2)).toBe('Alex Bell');
    expect(requests('data.transform')).toHaveLength(1);
  });
  it('replays the steps on another file and compares the two working copies without overwriting either', async () => {
    const { view, press } = screen('clean');
    await press('Load steps');
    await press('Apply 1 change');
    const before = view.table;
    const second = { ...source, handle: 'next', name: 'February.xlsx' };
    const other = example().sheet;
    call
      .mockResolvedValueOnce([second])
      .mockResolvedValueOnce({ ...book, name: second.name, sheets: [{ ...book.sheets[0]!, rows: 7 }] })
      .mockResolvedValueOnce(other);
    await press('Use on another file');
    expect(view.compare).toBe(before);
    expect(view.partner?.file.handle).toBe('next');
    expect(view.partner?.table.rows.map((r) => r.sourceRow)).toEqual([4, 6, 7]);
    expect(view.table).toBe(before);
    expect(requests('data.transform').at(-1)?.params.steps).toEqual(steps);
    expect(requests('sheet.export')).toHaveLength(0);
  });
  it('leaves the first sheet unchanged if the second selection is unreadable', async () => {
    const { view, w, press } = screen('clean');
    await press('Load steps');
    await press('Apply 1 change');
    const before = view.table;
    call.mockResolvedValueOnce([{ ...source, handle: '', error: { code: 'permissionDenied' } }]);
    await press('Use on another file');
    expect(w.find('[role=alert]').exists()).toBe(true);
    expect(view.compare).toBeNull();
    expect(view.table).toBe(before);
  });
  it('replays enabled steps in their new order, preserving the original after switches and edits', async () => {
    const { view, w, press } = screen('clean');
    await w.get('[aria-label="Action"]').setValue('spaces');
    await w.get('[aria-label="Column"]').setValue('Customer');
    await press('Preview changes');
    expect(view.preview?.(4, 2)).toBe('Alex Bell');
    expect(view.text(4, 2)).toBe('  Alex   Bell ');
    await press('Apply 1 change');
    await press('Load steps');
    expect(view.preview?.(5, 1)).toBe('Removed');
    await press('Apply 1 change');
    await w.get('[aria-label="Move step 2 up"]').trigger('click');
    await flushPromises();
    expect(
      requests('data.transform')
        .at(-1)
        ?.params.steps.map((s: TransformStep) => s.op),
    ).toEqual(['remove-duplicates', 'find-replace']);
    await w.get('[aria-label="Enable step 1"]').setValue(false);
    await flushPromises();
    expect(view.rows).toEqual([3, 4, 5, 6, 7]);
    expect(view.text(4, 2)).toBe('Alex Bell');
    await press('Save steps');
    expect(requests('data.saveProfile').at(-1)?.params.profile.steps).toEqual([expect.objectContaining({ op: 'find-replace' })]);
    await w.get('[aria-label="Enable step 1"]').setValue(true);
    await flushPromises();
    expect(view.rows).toEqual([3, 4, 6, 7]);
    await w.get('[aria-label="Edit step 2"]').trigger('click');
    await flushPromises();
    await w.get('[aria-label="Action"]').setValue('normalize-date');
    await press('Preview changes');
    expect(view.text(4, 2)).toBe('Alex Bell');
    await press('Apply 1 change');
    await press('Save steps');
    expect(
      requests('data.saveProfile')
        .at(-1)
        ?.params.profile.steps.map((s: TransformStep) => s.op),
    ).toEqual(['remove-duplicates', 'normalize-date']);
    expect(view.text(4, 2)).toBe('  Alex   Bell ');
  });
  it('keeps the previous steps if a move fails validation', async () => {
    const { w, view, press } = screen('clean');
    await press('Load steps');
    await press('Apply 1 change');
    await w.get('[aria-label="Action"]').setValue('spaces');
    await press('Preview changes');
    await press('Apply 1 change');
    const before = view.table;
    call.mockRejectedValueOnce({ code: 'invalidRequest', detail: 'Check the column.' });
    await w.get('[aria-label="Move step 2 up"]').trigger('click');
    await flushPromises();
    expect(view.table).toBe(before);
    expect(w.get('[role=alert]').text()).toContain('Check the column');
    await press('Save steps');
    expect(requests('data.saveProfile').at(-1)?.params.profile.steps[0]).toEqual(steps[0]);
  });
  it('invalidates a preview on edit or closing the panel', async () => {
    const { w, view, press } = screen('clean');
    await press('Load steps');
    expect(view.mark).toBeTruthy();
    await w.get('[aria-label="Action"]').setValue('split-column');
    expect(view.mark).toBeNull();
    expect(w.text()).not.toContain('Apply 1 change');
    await press('Load steps');
    await w.get('aside').trigger('keydown', { key: 'Escape' });
    expect(view.panel).toBeNull();
    expect(view.mark).toBeNull();
  });
  it('restores a cleaned sheet and its undo history on returning to that sheet', async () => {
    const { w, view, press } = screen('clean');
    await press('Load steps');
    await press('Apply 1 change');
    const again = example();
    again.book = view.book;
    again.panel = 'clean';
    await w.setProps({ view: again });
    expect(again.allRows).toEqual([3, 4, 6, 7]);
    await press('Undo');
    expect(again.text(5, 1)).toBe('000127');
    expect(again.table).toBeNull();
  });
  it.each(['cleaned', 'pasted', 'API'])('keeps all %s rows when inspecting the heading', async (kind) => {
    const table: DataTable = {
      sourceKind: 'json',
      sourceName: 'items.json',
      sheetName: null,
      availableSheets: [],
      delimiter: null,
      encoding: 'UTF-8',
      dateConvention: '1900',
      headers: ['ID'],
      columns: [{ index: 0, name: 'ID', inferred: 'text', emptyCount: 0, hasLeadingZeros: true, hasLongDigits: false }],
      rows: [
        { sourceRow: 2, cells: ['000127'], formulas: [null], doubtful: [] },
        { sourceRow: 3, cells: ['000128'], formulas: [null], doubtful: [] },
      ],
      warnings: [],
    };
    if (kind === 'pasted') table.sourceKind = 'clipboard';
    const view =
      kind === 'cleaned' ? example() : sheetView('tab', null, book, book.sheets[0]!, plainSheet(table, kind), undefined, table);
    if (kind === 'cleaned') {
      view.sheet.delimiter = ',';
      view.table = sheetTable(view);
    }
    const before = sheetTable(view);
    const w = mount(ReadingOptions, { props: { view, notices: [] } });
    opened.push(() => w.unmount());
    const heading = w.find('[aria-label="Heading row"]');
    if (heading.exists()) await heading.setValue(view.heading + 1);
    await w.get('form').trigger('submit');
    expect(sheetTable(view)).toEqual(before);
    expect(view.allRows).toEqual([view.heading, ...before.rows.map((r) => r.sourceRow)]);
    expect(w.find('input,select').exists()).toBe(false);
    expect(w.emitted('read')).toBeUndefined();
  });
  it('marks source columns when proposed columns are still outside the grid', () => {
    const view = example();
    const table = sheetTable(view);
    const result = {
      ...table,
      headers: [...table.headers, 'First', 'Last'],
      rows: table.rows.map((r) => ({ ...r, cells: [...r.cells, ...r.cells[1]!.trim().split(/ +/)] })),
    };
    const diff = changes(
      table,
      result,
      [{ op: 'split-column', column: 'Customer', delimiter: ' ', into: ['First', 'Last'] }],
      view.columns,
    );
    expect(diff.mark(5, 2)).toBe(true);
    expect(diff.mark(5, 1)).toBe(false);
  });
});
describe('Save a copy', () => {
  it('preserves displayed text and leaves a formula with no result blank', () => {
    const view = sheetView('id', source, book, book.sheets[0]!, sheet);
    expect(sheetTable(view).rows).toEqual([{ sourceRow: 4, cells: ['000127', ''] }]);
  });
  it('can project a single sheet and selected columns for comparison', () => {
    const view = example();
    const range = sheetTable(view, [7, 4], [2]);
    expect(range.availableSheets).toEqual([]);
    expect(range.headers).toEqual(['Customer']);
    expect(range.rows).toEqual([
      { sourceRow: 7, cells: ['Aster'] },
      { sourceRow: 4, cells: ['  Alex   Bell '] },
    ]);
  });
  it('sends exactly the filtered rows in their visible order with the original handle protected', async () => {
    const { w, view, press } = screen('save');
    view.order = [1, 2, 3, 7, 6];
    await nextTick();
    expect(w.text()).toContain('All rows (4)');
    expect(w.text()).toContain('Visible rows (2)');
    expect(w.text()).toMatch(/colours and formulas/i);
    await w.get('input[value="visible"]').setValue();
    await w.get('[aria-label="Format"]').setValue('csv');
    await press('Save a copy');
    const req = requests('sheet.export')[0];
    expect(req).toMatchObject({ handles: ['source'], saveGrant: 'copy', params: { format: 'csv' } });
    expect(req.params.table.rows).toEqual([
      { sourceRow: 7, cells: ['000129', 'Aster'] },
      { sourceRow: 6, cells: ['000128', '=2+2'] },
    ]);
    expect(view.text(6, 2)).toBe('=2+2');
    expect(view.table).toBeNull();
  });
  it('cancelling the file picker leaves the source untouched', async () => {
    const { view, press } = screen('save');
    call.mockResolvedValueOnce(null);
    await press('Save a copy');
    expect(requests('sheet.export')).toEqual([]);
    expect(view.table).toBeNull();
  });
});
