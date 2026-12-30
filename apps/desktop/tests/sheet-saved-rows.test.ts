import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import SendTo from '@/components/work/SendTo.vue';
import LargeWorkbook from '@/spreadsheet/LargeWorkbook.vue';
import SheetToolbar from '@/spreadsheet/SheetToolbar.vue';
import WorkbookScreen from '@/spreadsheet/WorkbookScreen.vue';
import { savedRows } from '@/spreadsheet/savedScope';
import { sheetView } from '@/spreadsheet/view';
import { book, sheet } from './workspace-examples';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const file = { name: book.name, handle: 'file', revision: 'one', bytes: 1500, error: null, info: null };
const close: (() => void)[] = [];
afterEach(() => {
  close.splice(0).forEach((fn) => fn());
  call.mockReset();
});

it('counts only saved Excel records, including hidden values and uncached formulas, in display order', async () => {
  call.mockResolvedValue(null);
  const data = (row: number, raw: string, column = 1, formula: string | null = null) => ({
    row,
    cells: [{ ...sheet.rows[0]!.cells[0]!, column, raw, text: raw, formula }],
  });
  const view = sheetView(
    'tab',
    file,
    book,
    { ...book.sheets[0]!, rows: 1000, columns: 52 },
    {
      ...sheet,
      heading: 1,
      merged: [],
      hiddenColumns: [2],
      hiddenRows: [8, 9],
      rows: [
        data(1, 'Name'),
        data(2, 'Beta'),
        data(4, 'Alpha'),
        data(6, 'X', 2),
        data(7, '', 1, '1+2'),
        data(9, 'Hidden'),
        data(1000, '', 52),
      ],
    },
  );
  const w = mount(WorkbookScreen, { props: { view } });
  close.push(() => w.unmount());
  await flushPromises();
  const send = w.getComponent(SendTo);
  expect(send.props('scope')).toMatchObject({ selected: 0, visible: 4, all: 5, hiddenColumns: 1 });
  view.order = [1, 7, 4, 3, 2, 1000];
  await flushPromises();
  view.selection = { firstRow: 3, lastRow: 5, firstColumn: 1, lastColumn: 1 };
  await flushPromises();
  const scope = send.props('scope')!;
  expect(scope).toMatchObject({ selected: 2, visible: 3, all: 5 });
  expect(await scope.read('selected')).toEqual([4, 2]);
  expect(await scope.read('visible')).toEqual([7, 4, 2]);
});

it('keeps empty delimited records but not the continuation lines of quoted fields', () => {
  const view = sheetView('tab', file, book, book.sheets[0]!, {
    ...sheet,
    delimiter: ';',
    heading: 1,
    rows: [sheet.rows[0]!, { row: 2, cells: [] }, sheet.rows[2]!],
  });
  expect(savedRows(view)).toEqual({
    all: 2,
    visible: [
      [2, 2],
      [3, 4],
    ],
  });
});

it('keeps dirty cells available as a copy but not a refreshable table in the regular grid', async () => {
  call.mockResolvedValue(null);
  const view = sheetView('tab', file, book, book.sheets[0]!, { ...sheet, merged: [] });
  const w = mount(WorkbookScreen, { props: { view } });
  close.push(() => w.unmount());
  await flushPromises();
  expect(w.getComponent(SendTo).props('canLinkTable')).toBe(true);
  await w.get('[role=grid]').trigger('keydown', { key: 'X' });
  await w.get('textarea[aria-label="Value or formula"]').trigger('keydown', { key: 'Enter' });
  await flushPromises();
  expect(view.text(1, 1)).toBe('X');
  view.selection = { firstRow: 1, firstColumn: 1, lastRow: 1, lastColumn: 1 };
  await flushPromises();
  const send = w.getComponent(SendTo);
  expect(send.props('scope')?.dirty).toBe(true);
  expect(send.props('canLinkTable')).toBe(false);
  expect(await send.props('rows')!()).toEqual([['X']]);
});

async function windowed(name: string, heading: number, savedHeading: number, dirty = false) {
  call.mockImplementation(async (_, { kind, params }) => {
    const version = params?.version;
    if (kind === 'table.open' || kind === 'table.preview')
      return {
        version,
        name: 'Orders',
        rows: 1000,
        heading,
        savedHeading,
        hiddenColumns: 1,
        columns: 1,
        sourceColumns: [1],
        looks: [],
        widths: [],
        notices: [],
        book,
        state: { changes: dirty ? 1 : 0, dirty, revision: 0, changedSheets: [] },
      };
    if (kind === 'table.window')
      return {
        version,
        data: params.rows.map((row: number) => ({ row, source: row, values: ['Name'], styles: [] })),
      };
    if (kind === 'table.view' && params.saved)
      return {
        version,
        all: 3,
        visible: [
          [2, 4],
          [4, 2],
        ],
      };
    return { version };
  });
  const w = mount(LargeWorkbook, { props: { file: { ...file, name } } });
  close.push(() => w.unmount());
  await flushPromises();
  return w;
}

it('excludes blank positions in the windowed grid without fetching every row', async () => {
  const w = await windowed(file.name, 1, 1);
  await w.get('[role=grid]').trigger('keydown', { key: 'ArrowDown' });
  await flushPromises();
  expect(call.mock.calls.some(([, p]) => p.kind === 'table.view' && p.params.saved)).toBe(false);
  await w.get('[aria-label="Send to"]').trigger('click');
  await flushPromises();
  const letters = [...document.querySelectorAll('button')].find((b) => b.textContent?.startsWith('Letters from a list'));
  expect(letters).toBeDefined();
  letters!.click();
  await flushPromises();
  expect(document.body.textContent).toContain('All saved rows (3)');
  expect(document.body.textContent).toContain('Hidden columns included: 1');
  const scope = w.getComponent(SendTo).props('scope')!;
  expect(scope).toMatchObject({ selected: 1, visible: 2, all: 3, hiddenColumns: 1 });
  expect(await scope.read('selected')).toEqual([4]);
  expect(await scope.read('visible')).toEqual([4, 2]);
  expect(call.mock.calls.some(([, p]) => p.kind === 'table.window' && !p.params.columns.length)).toBe(false);
});

it.each([
  [1, 2],
  [2, 3],
])('uses the physical heading after skipped lines (view %i, file %i)', async (heading, saved) => {
  const w = await windowed('list.csv', heading, saved);
  w.getComponent(SheetToolbar).props('commands').reading!.run();
  expect(w.emitted('read')?.[0]?.[1]).toMatchObject({ headerRow: saved - 1 });
});

it('keeps copying but not refreshable tables available in a dirty windowed grid', async () => {
  const w = await windowed(file.name, 1, 1, true);
  const send = w.getComponent(SendTo);
  expect(send.props('scope')?.dirty).toBe(true);
  expect(send.props('canLinkTable')).toBe(false);
  expect(await send.props('rows')!()).toEqual([['Name']]);
});
