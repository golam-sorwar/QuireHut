import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import LargeWorkbook from '@/spreadsheet/LargeWorkbook.vue';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

const look = (more = {}) => ({
  font: 'Calibri',
  size: 16,
  bold: false,
  italic: false,
  colour: null,
  fill: null,
  align: 'general',
  underline: false,
  strike: false,
  valign: 'bottom',
  ...more,
});
const cells = [
  ['Item', 'Amount'],
  ['Paper', '4'],
  ['Ink', '6'],
  ['', ''],
];
let open: ReturnType<typeof mount> | undefined;
afterEach(() => open?.unmount());
async function screen() {
  const steps: Record<string, unknown>[] = [];
  let revision = 0;
  const book = {
    sheets: [
      { name: 'List', hidden: false },
      { name: 'Notes', hidden: false },
    ],
    notices: [],
  };
  const state = () => ({
    revision,
    changes: revision,
    canUndo: revision > 0,
    canRedo: false,
    dirty: revision > 0,
    editedSheets: [],
    rows: 4,
    heading: 1,
    steps: [...steps],
  });
  call.mockReset().mockImplementation(async (_, { kind, params }) => {
    const { version } = params;
    if (kind === 'table.open' || kind === 'table.preview')
      return {
        version,
        rows: 4,
        columns: 2,
        name: params.sheet || 'List',
        heading: 1,
        sourceColumns: [1, 2],
        headings: ['Item', 'Amount'],
        book,
        widths: [],
        notices: [],
        looks: [look(), look({ bold: true, fill: '#ffee00' })],
        frozen: 0,
        frozenRows: 0,
        state: state(),
      };
    if (kind === 'table.window')
      return {
        version,
        data: params.rows.map((row: number) => ({
          row,
          source: row,
          values: cells[row - 1],
          styles: [
            ['text', row === 2 ? 1 : 0],
            [row > 1 && row < 4 ? 'number' : 'text', 0],
          ],
        })),
      };
    if (kind === 'table.cell') {
      const text = cells[params.row - 1]![params.column - 1]!;
      return {
        version,
        source: params.row,
        cell: { text, raw: text, kind: 'text', formula: null, look: params.row === 2 && params.column === 1 ? 1 : 0 },
      };
    }
    if (kind === 'table.change') {
      revision++;
      if (params.step) steps.push(params.step);
      return { version, ...state() };
    }
    return { version };
  });
  const w = mount(LargeWorkbook, {
    attachTo: document.body,
    props: { file: { name: 'List.xlsx', bytes: 900, handle: 'one', revision: 'x', info: null, error: null } },
  });
  open = w;
  await flushPromises();
  const changes = () => call.mock.calls.filter(([, p]) => p.kind === 'table.change').map(([, p]) => p.params);
  const grid = w.get('[role=grid]');
  const go = async (...keys: string[]) => {
    for (const key of keys) await grid.trigger('keydown', { key: key.replace('Shift+', ''), shiftKey: key.startsWith('Shift+') });
    await vi.waitFor(() => expect(call.mock.calls.at(-1)?.[1].kind).toMatch(/^table\.(cell|selection|window)$/));
    await new Promise((resolve) => setTimeout(resolve, 100));
    await flushPromises();
  };
  const press = async (label: string) => {
    await w.get(`[aria-label="${label}"]`).trigger('click');
    await flushPromises();
  };
  return { w, grid, go, press, changes };
}

it('formats the selected cells from the toolbar and the keyboard, then returns to the grid', async () => {
  const { w, grid, press, changes } = await screen();
  await press('Bold');
  expect(changes()[0]).toMatchObject({ edits: [{ row: 1, column: 1, style: { bold: true } }] });
  expect(document.activeElement).toBe(grid.element);
  expect(w.find('aside').exists()).toBe(false);
  await grid.trigger('keydown', { key: 'u', ctrlKey: true });
  await flushPromises();
  expect(changes()[1].edits[0].style).toEqual({ underline: true });
});

it('shows the size in points although the file is read in pixels', async () => {
  const { w } = await screen();
  expect(w.get<HTMLInputElement>('[aria-label="Font size"]').element.value).toBe('12');
  expect(w.get<HTMLSelectElement>('[aria-label=Font]').element.value).toBe('Calibri');
});

it('paints the copied look over other cells, including what the first cell does not have', async () => {
  const { grid, go, press, changes } = await screen();
  await go('ArrowDown');
  await press('Paint formatting');
  await go('ArrowRight');
  await grid.trigger('keydown', { key: 'Enter' });
  await flushPromises();
  expect(changes()).toHaveLength(1);
  expect(changes()[0].edits).toEqual([
    {
      row: 2,
      column: 2,
      style: expect.objectContaining({ bold: true, italic: false, fill: '#ffee00', colour: 'auto', size: 12 }),
    },
  ]);
  await press('Paint formatting');
  await grid.trigger('keydown', { key: 'Escape' });
  await grid.trigger('pointerup');
  await flushPromises();
  expect(changes()).toHaveLength(1);
});

it('starts a sum of the numbers above and leaves the formula open for changes', async () => {
  const { w, go, press, changes } = await screen();
  await go('ArrowRight', 'ArrowDown', 'ArrowDown', 'ArrowDown');
  await press('Functions');
  document.querySelector<HTMLElement>('[aria-label="Sum · SUM"]')!.click();
  await flushPromises();
  expect(w.get<HTMLTextAreaElement>('[aria-label="Value or formula"]').element.value).toBe('=SUM(B2:B3)');
  expect(changes()).toHaveLength(0);
});

it('places the result below a selection of several cells', async () => {
  const { w, go, press } = await screen();
  await go('ArrowRight', 'ArrowDown', 'Shift+ArrowDown');
  await press('Functions');
  document.querySelector<HTMLElement>('[aria-label="Average · AVERAGE"]')!.click();
  await flushPromises();
  expect(w.get<HTMLTextAreaElement>('[aria-label="Value or formula"]').element.value).toBe('=AVERAGE(B2:B3)');
  expect(w.get('.formula strong').text()).toBe('B4');
});

it('renames a sheet from its tab, keeps the new name on other sheets and reopens it by the name in the file', async () => {
  const { w, press, changes } = await screen();
  await press('Options for List');
  document.querySelector<HTMLElement>('[aria-label="Rename…"]')!.click();
  await flushPromises();
  await w.get('[aria-label="Sheet name"]').setValue('Costs');
  await w.get('[role=dialog] form').trigger('submit');
  await flushPromises();
  expect(changes()[0]).toMatchObject({ operation: 'layout', step: { op: 'renameSheet', name: 'Costs' } });
  await w.get('[role=tab][aria-label=Notes]').trigger('click');
  await flushPromises();
  await w.get('[role=tab][aria-label=Costs]').trigger('click');
  await flushPromises();
  expect(call.mock.calls.filter(([, p]) => p.kind === 'table.open').at(-1)?.[1].params.sheet).toBe('List');
});

it('says what to do with a sheet that is not in the file yet', async () => {
  const { w, press } = await screen();
  await press('New sheet');
  expect(w.get<HTMLInputElement>('[aria-label="Sheet name"]').element.value).toBe('Sheet1');
  await w.get('[role=dialog] form').trigger('submit');
  await flushPromises();
  await w.get('[role=tab][aria-label="Sheet1, New"]').trigger('click');
  expect(w.text()).toContain('Save a copy and open it to work on it.');
});

it('opens the File menu dialogs outside the toolbar, which can be folded away', async () => {
  const { w } = await screen();
  for (const [entry, title] of [
    ['Export…', 'Export spreadsheet'],
    ['Send to…', 'Send to'],
    ['Add to note…', 'Add to note'],
  ]) {
    await w
      .findAll('.titles button')
      .find((b) => b.text() === 'File')!
      .trigger('click');
    document.querySelector<HTMLElement>(`.functions [aria-label="${entry}"]`)!.click();
    await flushPromises();
    const dialog = document.querySelector<HTMLElement>('[role=dialog]');
    expect(dialog?.textContent).toContain(title);
    expect(dialog?.closest('.commands')).toBeNull();
    dialog!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    await flushPromises();
  }
});
