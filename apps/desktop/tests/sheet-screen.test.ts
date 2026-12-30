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
  wrap: false,
  turn: 0,
  edges: [null, null, null, null],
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
async function screen(name = 'List.xlsx') {
  const steps: Record<string, unknown>[] = [];
  const kept: Record<string, Record<string, string>> = {};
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
    changedSheets: [],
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
          notes: [1, 2].filter((c) => kept[`${row}:${c}`]?.comment),
          styles: [
            ['text', row === 2 ? 1 : 0],
            [row > 1 && row < 4 ? 'number' : 'text', 0],
          ],
        })),
      };
    if (kind === 'table.position') return { version, row: params.source <= cells.length ? params.source : null };
    if (kind === 'table.view') return { version, rows: cells.length, heading: 1, choices: [] };
    if (kind === 'table.cell') {
      const text = cells[params.row - 1]![params.column - 1]!;
      return {
        version,
        source: params.row,
        ...kept[`${params.row}:${params.column}`],
        cell: { text, raw: text, kind: 'text', formula: null, look: params.row === 2 && params.column === 1 ? 1 : 0 },
      };
    }
    if (kind === 'table.change') {
      revision++;
      if (params.step?.op === 'addSheet') {
        book.sheets.push({ ...book.sheets[0]!, name: params.step.name });
        return { version, revision, reopen: params.step.name };
      }
      if (params.step) steps.push(params.step);
      const { op, firstRow, firstColumn, text, address } = params.step ?? {};
      if (op === 'note') kept[`${firstRow}:${firstColumn}`] = { comment: text };
      if (op === 'link') kept[`${firstRow}:${firstColumn}`] = { link: address };
      return { version, ...state() };
    }
    return { version };
  });
  const w = mount(LargeWorkbook, {
    attachTo: document.body,
    props: { file: { name, bytes: 900, handle: 'one', revision: 'x', info: null, error: null } },
  });
  open = w;
  await flushPromises();
  const changes = () => call.mock.calls.filter(([, p]) => p.kind === 'table.change').map(([, p]) => p.params);
  const grid = w.get('[role=grid]');
  const go = async (...keys: string[]) => {
    for (const key of keys) await grid.trigger('keydown', { key: key.replace('Shift+', ''), shiftKey: key.startsWith('Shift+') });
    // A recovery checkpoint can arrive while a key is being handled.
    await vi.waitFor(() => {
      const latest = call.mock.calls.findLast(([, p]) => p?.kind !== 'table.draft');
      expect(latest?.[1].kind).toMatch(/^table\.(cell|selection|window)$/);
    });
    await new Promise((resolve) => setTimeout(resolve, 100));
    await flushPromises();
  };
  const press = async (label: string) => {
    await w.get(`[aria-label="${label}"]`).trigger('click');
    await flushPromises();
  };
  return { w, grid, go, press, changes };
}

it('looks up CSV source rows past the Excel limit and ignores a reply after Escape', async () => {
  const { w, grid } = await screen('List.csv');
  const original = call.getMockImplementation()!;
  let reply!: () => void;
  call.mockImplementation((command, request) => {
    if (request.kind !== 'table.position') return original(command, request);
    return new Promise((resolve) => {
      reply = () => resolve({ version: request.params.version, row: 3 });
    });
  });
  await grid.trigger('keydown', { key: 'g', ctrlKey: true });
  const dialog = w.get('[role=dialog]');
  await dialog.get('input').setValue('B1500000');
  await dialog.get('form').trigger('submit');
  expect(call.mock.calls.some(([, p]) => p.kind === 'table.position' && p.params.source === 1500000)).toBe(true);
  await dialog.trigger('keydown', { key: 'Escape' });
  await grid.trigger('keydown', { key: 'ArrowDown' });
  reply();
  await flushPromises();
  expect(w.get('.formula strong').text()).toBe('A2');
});

it('reviews the visible range and target count before filling a series through the existing editor', async () => {
  const { w, grid, changes, press } = await screen();
  await grid.trigger('keydown', { key: 'g', ctrlKey: true });
  const input = w.get('[role=dialog] input');
  expect(document.activeElement).toBe(input.element);
  for (const value of ['B0', 'B2:B9', 'B2:C3']) {
    await input.setValue(value);
    await w.get('[role=dialog] form').trigger('submit');
    await flushPromises();
    expect(w.get('[role=dialog] [role=alert]').text()).toBeTruthy();
    expect(w.get('.formula strong').text()).toBe('A1');
  }
  await input.setValue('$b$2:B4');
  await w.get('[role=dialog] form').trigger('submit');
  await flushPromises();
  expect(w.get('.formula strong').text()).toBe('B2:B4');
  expect(document.activeElement).toBe(grid.element);
  await w.get('[data-title=Edit]').trigger('click');
  await press('Bulk edit…');
  const dialog = w.get('[role=dialog]');
  expect(dialog.text()).toContain('B2:B4');
  expect(dialog.text()).toContain('3 visible cells');
  await dialog.get('select').setValue('series');
  expect(dialog.text()).toContain('2 cells');
  expect(changes()).toEqual([]);
  await dialog.get('form').trigger('submit');
  await flushPromises();
  expect(changes()).toMatchObject([
    {
      view: true,
      edits: [
        { row: 3, column: 2, value: '5' },
        { row: 4, column: 2, value: '6' },
      ],
    },
  ]);
});

it('shows sort priorities, changes direction in place and clears only sorting', async () => {
  const { w, grid, press } = await screen();
  const apply = async (name: string) => {
    await w
      .findAll('aside button')
      .find((b) => b.text() === name)!
      .trigger('click');
    await flushPromises();
  };
  await press('Filter');
  await w.get('input[aria-label=Value]').setValue('Paper');
  await apply('Apply filter');
  await apply('Sort ascending');
  await grid.trigger('keydown', { key: 'ArrowRight' });
  await w.get('aside input[type=checkbox]').setValue(true);
  await apply('Sort descending');
  await grid.trigger('keydown', { key: 'ArrowLeft' });
  await apply('Sort descending');
  const query = () => call.mock.calls.filter(([, p]) => p.kind === 'table.view' && !p.params.choices).at(-1)?.[1].params.query;
  expect(query().sort).toEqual([
    { col: 1, number: false, desc: true },
    { col: 2, number: true, desc: true },
  ]);
  await press('Filter');
  expect(w.text()).toContain('Item descending');
  expect(w.text()).toContain('Amount descending');
  await w.get('[data-title=Data]').trigger('click');
  await press('Clear sort');
  expect(query()).toEqual({ filters: [{ col: 1, op: 'equals', value: 'Paper' }], sort: [] });
});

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

it('goes along the sheet tabs with the arrow keys and opens a sheet only when asked', async () => {
  const { w } = await screen();
  expect([...w.get('[role=tablist]').element.children].every((e) => e.getAttribute('role') === 'tab')).toBe(true);
  const tab = (name: string) => w.get(`[role=tab][aria-label=${name}]`);
  const opens = () => call.mock.calls.filter(([, p]) => p.kind === 'table.open' || p.kind === 'table.preview').length;
  const before = opens();
  expect([tab('List'), tab('Notes')].map((t) => t.attributes('tabindex'))).toEqual(['0', '-1']);
  (tab('List').element as HTMLElement).focus();
  for (const [key, name] of [
    ['ArrowRight', 'Notes'],
    ['ArrowRight', 'List'],
    ['ArrowLeft', 'Notes'],
    ['Home', 'List'],
    ['End', 'Notes'],
  ]) {
    await w.get('[role=tab]:focus').trigger('keydown', { key });
    expect(document.activeElement).toBe(tab(name!).element);
  }
  expect(opens()).toBe(before);
  await tab('Notes').trigger('click');
  await flushPromises();
  expect([tab('List'), tab('Notes')].map((t) => t.attributes('tabindex'))).toEqual(['-1', '0']);
  expect(tab('Notes').attributes('aria-selected')).toBe('true');
  expect(document.activeElement).toBe(w.get('[role=grid]').element);
});

it('opens a sheet that is not in the file yet for work', async () => {
  const { w, press } = await screen();
  await press('New sheet');
  expect(w.get<HTMLInputElement>('[aria-label="Sheet name"]').element.value).toBe('Sheet1');
  await w.get('[role=dialog] form').trigger('submit');
  await flushPromises();
  expect(call.mock.calls.filter(([, p]) => p.kind === 'table.open').at(-1)?.[1].params.sheet).toBe('Sheet1');
  expect(w.get('[role=tab][aria-label="Sheet1"]').attributes('aria-selected')).toBe('true');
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

const dialog = () => document.querySelector<HTMLElement>('dialog, [role=dialog]')!;
async function fillIn(name: string, text: string) {
  const field = dialog().querySelector<HTMLInputElement>(`[aria-label="${name}"]`)!;
  field.value = text;
  field.dispatchEvent(new Event('input', { bubbles: true }));
  await flushPromises();
  dialog()
    .querySelector('form')!
    .dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
  await flushPromises();
}
it('gives a cell a link and a comment, and takes them away', async () => {
  const { w, grid, go, changes } = await screen();
  await go('ArrowDown');
  await grid.trigger('keydown', { key: 'k', ctrlKey: true });
  await flushPromises();
  await fillIn('Link address', 'not an address');
  expect(dialog().textContent).toContain('Enter a web address');
  expect(changes()).toHaveLength(0);
  await fillIn('Link address', 'example.com/a');
  expect(changes()[0]).toMatchObject({
    step: { op: 'link', firstRow: 2, lastRow: 2, firstColumn: 1, lastColumn: 1, address: 'https://example.com/a' },
    edits: [{ row: 2, column: 1, style: { underline: true, colour: '#0563c1' } }],
  });
  // The words of the cell stay.
  expect(changes()[0].edits[0]).not.toHaveProperty('value');
  await go();
  expect(w.get('.follow').text()).toBe('Copy address');
  await go('ArrowRight');
  await grid.trigger('keydown', { key: 'F2', shiftKey: true });
  await flushPromises();
  await fillIn('Comment text', 'Ask Kim');
  expect(changes()[1].step).toMatchObject({ op: 'note', firstRow: 2, firstColumn: 2, text: 'Ask Kim' });
  await go();
  expect(w.findAll('.noted')).toHaveLength(1);
  await w.get('[aria-label="Comment: Ask Kim"]').trigger('click');
  await flushPromises();
  [...dialog().querySelectorAll('button')].find((b) => b.textContent!.includes('Remove'))!.click();
  await flushPromises();
  expect(changes()[2].step.text).toBe('');
});

it('makes the sheet larger for a block that goes below its last row', async () => {
  const { grid, go, changes } = await screen();
  const paste = async (text: string) => {
    const event = new Event('paste', { bubbles: true, cancelable: true });
    Object.defineProperty(event, 'clipboardData', { value: { getData: () => text } });
    grid.element.dispatchEvent(event);
    await flushPromises();
  };
  await go('ArrowDown', 'ArrowDown');
  await paste('1\n2');
  expect(changes()[0]).toMatchObject({ edits: [{ row: 3 }, { row: 4 }] });
  await paste('1\n2\n3');
  expect(changes()[1]).toMatchObject({ operation: 'paste', row: 3, column: 1, text: '1\n2\n3', formulas: false });
});
