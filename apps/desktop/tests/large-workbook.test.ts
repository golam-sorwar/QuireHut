import { mount, flushPromises } from '@vue/test-utils';
import { it, expect, vi } from 'vitest';
import { savers, unsaved } from '@/lib/store';
import { AppError } from '@/lib/bridge';
import LargeWorkbook from '@/spreadsheet/LargeWorkbook.vue';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
it('reads the first window and the full index in order without ever asking for every row', async () => {
  call.mockImplementation(async (_, { kind, params }) => {
    const version = params.version;
    if (['table.open', 'table.preview'].includes(kind))
      return {
        version,
        rows: kind === 'table.open' ? 1000001 : 128,
        columns: 2,
        name: 'List',
        heading: 1,
        sourceColumns: [1, 2],
        book: { sheets: [{ name: 'List' }] },
        widths: [],
        notices: [],
        looks: [],
      };
    if (kind === 'table.position') return { version, row: 800000, column: 2 };
    if (kind === 'table.window')
      return {
        version,
        data: params.rows.map((r: number) => ({
          row: r,
          source: r,
          values: [r === 1 ? 'Order' : '000127', r === 1 || r === 800000 ? 'Cork' : ''],
          styles: [],
        })),
      };
    return { version };
  });
  const w = mount(LargeWorkbook, {
    props: { file: { name: 'List.csv', bytes: 90000000, handle: 'one', revision: 'x', info: null, error: null } },
  });
  await flushPromises();
  expect(w.get('[role=grid]').attributes('aria-rowcount')).toBe('1000002');
  expect(w.text()).toContain('000127');
  const commands = call.mock.calls.map(([, p]) => p.kind);
  expect(commands.indexOf('table.window')).toBeLessThan(commands.indexOf('table.open'));
  expect(commands).not.toContain('sheet.content');
  expect(call.mock.calls.filter(([, p]) => p.kind === 'table.window').every(([, p]) => p.params.rows.length < 100)).toBe(true);
  await w.get('[role=grid]').trigger('keydown', { key: 'ArrowRight' });
  await w.get('[role=grid]').trigger('keydown', { key: 'ArrowDown', ctrlKey: true });
  await flushPromises();
  expect(call.mock.calls.find(([, p]) => p.kind === 'table.position')?.[1].params).toMatchObject({
    row: 1,
    column: 2,
    direction: 'down',
  });
  expect(w.get('[role=row][aria-rowindex="800001"] [aria-colindex="3"]').attributes('aria-selected')).toBe('true');
  w.unmount();
  expect(call.mock.calls.at(-1)?.[1].kind).toBe('table.close');
});

const copyText = vi.hoisted(() => vi.fn().mockResolvedValue(true));
vi.mock('@/lib/clipboard', async (real) => ({ ...(await real<typeof import('@/lib/clipboard')>()), copyText }));
async function openCell(text: string, formula: string | null = null, id?: string, stale = false) {
  call.mockReset().mockImplementation(async (_, { kind, params }) => {
    const { version } = params;
    if (['table.open', 'table.preview'].includes(kind))
      return {
        version,
        rows: 1,
        columns: 1,
        name: 'List',
        heading: 1,
        sourceColumns: [1],
        book: { sheets: [{ name: 'List' }], notices: ['Macros are not run.'] },
        widths: [],
        notices: ['Saved results only.'],
        looks: [],
      };
    if (kind === 'table.change')
      return {
        version,
        rows: 1,
        heading: 1,
        revision: 1,
        changes: 1,
        canUndo: true,
        canRedo: false,
        dirty: true,
        changedSheets: ['List'],
      };
    if (kind === 'table.cell')
      return { version, source: 1, cell: { text, formula, doubtful: stale || (formula !== null && !text) } };
    if (kind === 'table.window')
      return {
        version,
        data: [
          {
            row: 1,
            source: 1,
            values: [!params.copy && text.length > 4096 ? text.slice(0, 4096) + '…' : text],
            styles: [['number', 0, stale]],
          },
        ],
      };
    return { version };
  });
  const w = mount(LargeWorkbook, {
    props: { id, file: { name: 'List.xlsm', bytes: 900000, handle: 'one', revision: 'x', info: null, error: null } },
  });
  await flushPromises();
  return w;
}
it('copies full values without the clipped grid preview', async () => {
  const text = 'S'.repeat(5000);
  const w = await openCell(text);
  try {
    await w.get('[role=grid]').trigger('keydown', { key: 'c', ctrlKey: true });
    await flushPromises();
    expect(copyText).toHaveBeenCalledWith(text);
  } finally {
    w.unmount();
  }
});
it('leaves the clipboard unchanged if the complete selection exceeds the worker limit', async () => {
  const w = await openCell('Long text');
  copyText.mockClear();
  try {
    call.mockRejectedValueOnce({ code: 'invalidRequest', detail: 'Select a smaller part of the sheet.' });
    await w.get('[role=grid]').trigger('keydown', { key: 'c', metaKey: true });
    await flushPromises();
    expect(copyText).not.toHaveBeenCalled();
    expect(w.get('[role=alert]').text()).toContain('Select a smaller part of the sheet.');
  } finally {
    w.unmount();
  }
});
it('preserves line breaks and displays both file and sheet notices', async () => {
  const w = await openCell('First line\nSecond line');
  try {
    const full = w.get<HTMLTextAreaElement>('textarea[aria-label="Value or formula"]').element;
    expect(full.value).toBe('First line\nSecond line');
    expect(Number(full.rows)).toBe(2);
    expect(full.readOnly).toBe(true);
    expect(w.text()).toContain('Macros are not run.');
    expect(w.text()).toContain('Saved results only.');
  } finally {
    w.unmount();
  }
});
it.each([
  ['', '', '', true],
  ['0', '', '0', false],
  ['', 'SUM(A2:A3)', '=SUM(A2:A3)', true],
  ['', null, '', false],
] as const)('shows saved value %s and formula %s without inventing a missing result', async (text, formula, value, missing) => {
  const w = await openCell(text, formula);
  try {
    expect(w.get<HTMLTextAreaElement>('[aria-label="Value or formula"]').element.value).toBe(value);
    expect(w.text().includes('This formula has no saved result.')).toBe(missing);
  } finally {
    w.unmount();
  }
});

it('restores a large sheet’s range, zoom, ordering and filters without applying them to its neighbour', async () => {
  call.mockReset().mockImplementation(async (_, { kind, params }) => {
    const { version, query, sheet } = params;
    if (['table.open', 'table.preview', 'table.view'].includes(kind))
      return {
        version,
        rows: kind === 'table.preview' ? 8 : query.filters.length ? 51 : 1000001,
        columns: 2,
        name: sheet || 'January',
        heading: 1,
        sourceColumns: [1, 2],
        headings: ['Order', 'Campus'],
        book: { sheets: [{ name: 'January' }, { name: 'February' }], notices: [] },
        widths: [],
        notices: [],
        looks: [],
      };
    if (kind === 'table.window')
      return { version, data: params.rows.map((r: number) => ({ row: r, source: r, values: ['000127', 'Cork'], styles: [] })) };
    return { version };
  });
  const w = mount(LargeWorkbook, {
    props: { file: { name: 'year.xlsx', handle: 'year', revision: 'x', bytes: 98000000, info: null, error: null } },
  });
  try {
    const click = async (label: string) => {
      await w
        .findAll('button')
        .find((b) => b.text().trim() === label || b.attributes('aria-label') === label)!
        .trigger('click');
      await flushPromises();
    };
    await flushPromises();
    await w.get('select[aria-label=Zoom]').setValue('120');
    await w.get('[role=grid]').trigger('keydown', { key: 'ArrowRight' });
    await click('Filter');
    await w.get('aside input:not([type=checkbox])').setValue('Cork');
    await click('Apply filter');
    await click('Sort descending');
    await w.get('[role=grid]').trigger('keydown', { key: 'End', ctrlKey: true });
    await flushPromises();
    const top = (w.get('[role=grid]').element as HTMLElement).scrollTop;
    expect(top).toBeGreaterThan(0);
    await click('February');
    expect(w.get<HTMLSelectElement>('select[aria-label=Zoom]').element.value).toBe('100');
    expect(w.get('[role=grid]').attributes('aria-rowcount')).toBe('1000002');
    await click('January');
    expect(w.get<HTMLSelectElement>('select[aria-label=Zoom]').element.value).toBe('120');
    expect(w.get('[role=grid]').attributes('aria-rowcount')).toBe('52');
    expect(w.get('[role=row][aria-rowindex="52"] [aria-colindex="3"]').attributes('aria-selected')).toBe('true');
    expect((w.get('[role=grid]').element as HTMLElement).scrollTop).toBe(top);
    expect(call.mock.calls.filter(([, p]) => p.kind === 'table.open').at(-1)?.[1].params.query).toMatchObject({
      filters: [{ col: 2, value: 'Cork' }],
      sort: [{ desc: true }],
    });
  } finally {
    w.unmount();
  }
});

it('edits the last visible row through one sparse message and restores the exact text with keyboard undo', async () => {
  let content = '000127',
    revision = 0;
  call.mockReset().mockImplementation(async (_, { kind, params }) => {
    const { version } = params;
    const state = () => ({
      revision,
      rows: 1000001,
      heading: 1,
      changes: content === '000127' ? 0 : 1,
      dirty: content !== '000127',
      canUndo: content !== '000127',
      canRedo: revision === 2,
      changedSheets: ['List'],
    });
    if (['table.open', 'table.preview'].includes(kind))
      return {
        version,
        rows: kind === 'table.open' ? 1000001 : 128,
        columns: 1,
        heading: 1,
        name: 'List',
        sourceColumns: [1],
        widths: [],
        looks: [],
        notices: [],
        book: { sheets: [{ name: 'List' }] },
        state: state(),
      };
    if (kind === 'table.window')
      return { version, data: params.rows.map((row: number) => ({ row, source: row, values: [content], styles: [] })) };
    if (kind === 'table.change') {
      content = params.edits[0].value;
      revision++;
      return { version, ...state() };
    }
    if (kind === 'table.history') {
      content = '000127';
      revision++;
      return { version, ...state() };
    }
    if (kind === 'table.cell') return { version, source: params.row, cell: { text: content, raw: content, kind: 'text' } };
    return { version };
  });
  const w = mount(LargeWorkbook, {
    props: { file: { name: 'List.csv', bytes: 90000000, handle: 'one', revision: 'x', info: null, error: null } },
  });
  try {
    await flushPromises();
    const grid = w.get('[role=grid]');
    expect(grid.attributes('aria-readonly')).toBe('false');
    await grid.trigger('keydown', { key: 'End', ctrlKey: true });
    await flushPromises();
    await grid.trigger('keydown', { key: '7' });
    await flushPromises();
    const line = w.get<HTMLTextAreaElement>('[aria-label="Value or formula"]');
    expect(line.element.value).toBe('7');
    await line.setValue('000128');
    await line.trigger('keydown', { key: 'Enter' });
    await flushPromises();
    expect(call.mock.calls.find(([, p]) => p.kind === 'table.change')?.[1].params).toMatchObject({
      view: true,
      revision: 0,
      edits: [{ row: 1000001, column: 1, kind: 'text', value: '000128' }],
    });
    expect(w.text()).toContain('Not saved');
    expect(w.text()).toContain('000128');
    await grid.trigger('keydown', { key: 'z', ctrlKey: true });
    await flushPromises();
    expect(w.text()).toContain('000127');
    expect(w.text()).toContain('Saved');
    expect(call.mock.calls.find(([, p]) => p.kind === 'table.history')?.[1].params).toMatchObject({ act: 'undo', revision: 1 });
    expect(call.mock.calls.some(([, p]) => p.kind === 'sheet.content')).toBe(false);
  } finally {
    w.unmount();
  }
});
it('keeps a typed cell in its own record by leaving the order and the filters alone until it is finished', async () => {
  let order = ['Item', 'Zinc', 'Apple'],
    revision = 0;
  call.mockReset().mockImplementation(async (_, { kind, params }) => {
    const { version } = params;
    const state = () => ({ revision, rows: 3, heading: 1, changes: revision, dirty: !!revision, changedSheets: ['List'] });
    const sheet = { version, rows: 3, columns: 1, heading: 1, name: 'List', sourceColumns: [1], headings: ['Item'] };
    if (['table.open', 'table.preview'].includes(kind))
      return { ...sheet, widths: [], looks: [], notices: [], book: { sheets: [{ name: 'List' }] }, state: state() };
    if (kind === 'table.view' && params.choices) return { version, choices: [] };
    if (kind === 'table.view') {
      if (params.query.sort.length) order = ['Item', 'Apple', 'Zinc'];
      return sheet;
    }
    if (kind === 'table.window')
      return { version, data: params.rows.map((row: number) => ({ row, source: row, values: [order[row - 1]], styles: [] })) };
    if (kind === 'table.change') {
      order[params.edits[0].row - 1] = params.edits[0].value;
      revision++;
      return { version, ...state() };
    }
    if (kind === 'table.cell')
      return { version, source: params.row, cell: { text: order[params.row - 1], raw: order[params.row - 1], kind: 'text' } };
    return { version };
  });
  const w = mount(LargeWorkbook, {
    props: { file: { name: 'List.csv', bytes: 90000000, handle: 'one', revision: 'x', info: null, error: null } },
  });
  try {
    const button = (label: string) =>
      w.findAll('button').find((b) => b.text().trim() === label || b.attributes('aria-label') === label)!;
    const press = async (label: string) => {
      await button(label).trigger('click');
      await flushPromises();
    };
    const views = () => call.mock.calls.filter(([, p]) => p.kind === 'table.view' && !p.params.choices);
    await flushPromises();
    const grid = w.get('[role=grid]');
    await grid.trigger('keydown', { key: 'ArrowDown' });
    await flushPromises();
    await press('Filter');
    await grid.trigger('keydown', { key: 'Z' });
    await flushPromises();
    const line = w.get<HTMLTextAreaElement>('[aria-label="Value or formula"]');
    await line.setValue('Zinc plates');
    for (const label of ['Apply filter', 'Sort ascending', 'Sort descending']) {
      expect(button(label).attributes('disabled'), label).toBeDefined();
      await press(label);
    }
    // A view that was kept and the rows behind a summary change the order too.
    w.findComponent({ name: 'SavedViews' }).vm.$emit('show', [], [{ col: 1, number: false, desc: false }]);
    await flushPromises();
    expect(w.text()).toContain('Finish the current cell first.');
    expect(views()).toEqual([]);
    await line.trigger('keydown', { key: 'Enter' });
    await flushPromises();
    expect(call.mock.calls.find(([, p]) => p.kind === 'table.change')?.[1].params.edits).toMatchObject([
      { row: 2, column: 1, value: 'Zinc plates' },
    ]);
    expect(order).toEqual(['Item', 'Zinc plates', 'Apple']);
    // With the cell finished, the same button sorts.
    await press('Sort ascending');
    expect(views().at(-1)?.[1].params.query.sort).toMatchObject([{ col: 1, desc: false }]);
  } finally {
    w.unmount();
  }
});
it('sends replace and cleaning to the worker rather than gathering rows on the page', async () => {
  const w = await openCell('Example');
  try {
    const press = async (label: string) => {
      await w
        .findAll('button')
        .find((b) => b.text().trim() === label || b.attributes('aria-label') === label)!
        .trigger('click');
      await flushPromises();
    };
    await press('Find');
    await w.get('input[type=search]').setValue('Example');
    await w.get('input[aria-label="Replace with"]').setValue('Corrected');
    await press('Replace all');
    expect(call.mock.calls.find(([, p]) => p.kind === 'table.change')?.[1].params).toMatchObject({
      operation: 'replace',
      needle: 'Example',
      replace: 'Corrected',
    });
    await press('Clean');
    await w.get('select[aria-label=Action]').setValue('spaces');
    await w.get('aside form').trigger('submit');
    await flushPromises();
    expect(call.mock.calls.find(([, p]) => p.params.operation === 'previewClean')?.[1].params).toMatchObject({
      action: 'spaces',
      column: 1,
    });
    expect(call.mock.calls.some(([, p]) => p.kind === 'sheet.content' || p.kind === 'data.import')).toBe(false);
  } finally {
    w.unmount();
  }
});
it('sends a single list rule and a colour rule for the selected range', async () => {
  const w = await openCell('Example');
  try {
    await w.get('[data-title=Edit]').trigger('click');
    await w.get('[aria-label="More workbook changes…"]').trigger('click');
    await w.get('select[aria-label="Layout action"]').setValue('choiceList');
    await w.get('textarea[aria-label="List items"]').setValue('Accepted\nPending');
    await w.get('aside form').trigger('submit');
    await flushPromises();
    await w.get('select[aria-label="Layout action"]').setValue('colourRule');
    await w.get('input[aria-label="Compare value"]').setValue('80');
    await w.get('aside form').trigger('submit');
    await flushPromises();
    const steps = call.mock.calls.filter(([, p]) => p.kind === 'table.change').map(([, p]) => p.params.step);
    expect(steps[0]).toEqual({
      op: 'choiceList',
      firstRow: 1,
      firstColumn: 1,
      lastRow: 1,
      lastColumn: 1,
      values: ['Accepted', 'Pending'],
    });
    expect(steps[1]).toMatchObject({
      op: 'colourRule',
      firstRow: 1,
      firstColumn: 1,
      lastRow: 1,
      lastColumn: 1,
      kind: 'greater',
      value: '80',
    });
  } finally {
    w.unmount();
  }
});
it('evaluates pasted formulas only after an explicit menu action and confirmation', async () => {
  const w = await openCell('Example');
  try {
    const press = async (label: string) => {
      const control = w.findAll('button').find((b) => b.text().trim() === label || b.attributes('aria-label') === label);
      expect(control).toBeDefined();
      await control!.trigger('click');
    };
    await w.get('[role=grid]').trigger('paste', { clipboardData: { getData: () => '=1+2' } });
    await flushPromises();
    const changes = () => call.mock.calls.filter(([, p]) => p.kind === 'table.change').map(([, p]) => p.params.edits);
    expect(changes()).toEqual([[{ row: 1, column: 1, kind: 'text', value: '=1+2' }]]);
    await press('Edit');
    await press('Paste formulas…');
    await w.get('textarea[aria-label="Formulas and values"]').setValue('=1+2');
    expect(changes()).toHaveLength(1);
    await w.get('aside form').trigger('submit');
    await flushPromises();
    expect(changes()[1]).toEqual([{ row: 1, column: 1, kind: 'formula', value: '=1+2' }]);
    expect(w.find('textarea[aria-label="Formulas and values"]').exists()).toBe(false);
  } finally {
    w.unmount();
  }
});

it('keeps unsaved changes protected during and after a comparison', async () => {
  const id = 'compare-guard';
  const w = await openCell('Example', null, id);
  try {
    await w.get('[role=grid]').trigger('keydown', { key: 'Delete' });
    await flushPromises();
    expect(unsaved.get(id)?.()).toBe(true);
    unsaved.set(id, () => false);
    await w.setProps({ embedded: true });
    await flushPromises();
    expect(unsaved.get(id)?.()).toBe(true);
    expect(savers.has(id)).toBe(false);
    await w.setProps({ embedded: false });
    await flushPromises();
    expect(unsaved.get(id)?.()).toBe(true);
    expect(savers.has(id)).toBe(true);
  } finally {
    w.unmount();
  }
  expect(unsaved.has(id)).toBe(false);
});

it('marks a stale saved formula while retaining the last known result', async () => {
  const w = await openCell('27', 'UNSUPPORTED(9)', undefined, true);
  try {
    expect(w.get('[role=gridcell] .unverified').text()).toBe('27');
    expect(w.text()).toContain('Showing the saved result. Check this formula in Excel.');
    expect(w.get<HTMLTextAreaElement>('[aria-label="Value or formula"]').element.value).toBe('=UNSUPPORTED(9)');
  } finally {
    w.unmount();
  }
});

it('waits for the accepted edit revision before refreshing a resized viewport', async () => {
  const w = await openCell('before');
  const respond = call.getMockImplementation()!;
  let release!: () => void;
  const pause = new Promise<void>((resolve) => (release = resolve));
  try {
    await w.get('[role=grid]').trigger('keydown', { key: '2' });
    await flushPromises();
    call.mockImplementation(async (op, payload) => {
      if (payload.kind === 'table.change') await pause;
      return respond(op, payload);
    });
    await w.get('[aria-label="Value or formula"]').trigger('keydown', { key: 'Enter' });
    await flushPromises();
    expect(call.mock.calls.at(-1)?.[1].kind).toBe('table.change');
    call.mockClear();
    w.getComponent({ name: 'WorkGrid' }).vm.$emit('viewport', [1], [1]);
    await flushPromises();
    expect(call.mock.calls.filter(([, p]) => p.kind === 'table.window')).toHaveLength(0);
    release();
    await flushPromises();
    expect(call.mock.calls.find(([, p]) => p.kind === 'table.window')?.[1].params.revision).toBe(1);
  } finally {
    release();
    w.unmount();
  }
});

it('refreshes layout metadata immediately and exposes insert, delete, hide, and freeze in menus', async () => {
  call.mockReset().mockImplementation(async (_, { kind, params }) => {
    const { version } = params;
    if (['table.open', 'table.preview'].includes(kind))
      return {
        version,
        rows: 4,
        columns: 2,
        name: 'List',
        heading: 1,
        sourceColumns: [1, 2],
        headings: ['Item', 'Amount'],
        book: { sheets: [{ name: 'List', hidden: false, rows: 4, columns: 2 }], notices: [] },
        widths: [100, 100],
        notices: [],
        looks: [],
        frozen: 0,
        frozenRows: 0,
        state: {
          revision: 0,
          changes: 0,
          canUndo: false,
          canRedo: false,
          dirty: false,
          changedSheets: [],
          rows: 4,
          heading: 1,
          steps: [],
        },
      };
    if (kind === 'table.change')
      return {
        version,
        revision: 1,
        changes: 1,
        canUndo: true,
        canRedo: false,
        dirty: true,
        changedSheets: ['List'],
        rows: 5,
        columns: 2,
        heading: 2,
        frozen: 0,
        frozenRows: 1,
        steps: [params.step],
      };
    if (kind === 'table.window')
      return {
        version,
        data: params.rows.map((r: number) => ({
          row: r,
          source: r,
          values: [r === 1 ? '' : 'Item', ''],
          styles: [],
        })),
      };
    return { version };
  });
  const w = mount(LargeWorkbook, {
    props: { file: { name: 'List.xlsx', bytes: 1024, handle: 'one', revision: 'x', info: null, error: null } },
  });
  try {
    await flushPromises();
    const click = async (label: string) => {
      await w
        .findAll('button')
        .find((b) => b.text().trim() === label || b.attributes('aria-label') === label)!
        .trigger('click');
      await flushPromises();
    };
    await click('Insert');
    await click('Insert row above');
    expect(call.mock.calls.find(([, p]) => p.kind === 'table.change')?.[1].params).toMatchObject({
      operation: 'layout',
      step: { op: 'insertRow', at: 1 },
    });
    expect(w.get('[role=grid]').attributes('aria-rowcount')).toBe('6');
  } finally {
    w.unmount();
  }
});

it('disables and explains streaming-blocked layout actions before starting on huge workbooks', async () => {
  call.mockReset().mockImplementation(async (_, { kind, params }) => {
    const { version } = params;
    if (['table.open', 'table.preview'].includes(kind))
      return {
        version,
        rows: 60000,
        columns: 2,
        name: 'Huge',
        heading: 1,
        sourceColumns: [1, 2],
        headings: ['A', 'B'],
        book: { sheets: [{ name: 'Huge', hidden: false, rows: 60000, columns: 2 }], notices: [] },
        widths: [],
        notices: [],
        looks: [],
        state: {
          revision: 0,
          changes: 0,
          canUndo: false,
          canRedo: false,
          dirty: false,
          changedSheets: [],
          rows: 60000,
          heading: 1,
          steps: [],
        },
      };
    if (kind === 'table.window') return { version, data: [{ row: 1, source: 1, values: ['A', 'B'], styles: [] }] };
    return { version };
  });
  const w = mount(LargeWorkbook, {
    props: { file: { name: 'Huge.xlsx', bytes: 40_000_000, handle: 'huge', revision: 'h', info: null, error: null } },
  });
  try {
    await flushPromises();
    await w.get('[data-title=Edit]').trigger('click');
    await w.get('[aria-label="More workbook changes…"]').trigger('click');
    await flushPromises();
    await w.get('select[aria-label="Layout action"]').setValue('insertColumn');
    await flushPromises();
    expect(w.get('aside').text()).toContain('not available when streaming');
    expect(w.get('aside button.primary').attributes('disabled')).toBeDefined();
  } finally {
    w.unmount();
  }
});

it('routes paste over 10,000 cells to the worker as one bulk step', async () => {
  const w = await openCell('Seed');
  try {
    const bulkText = 'val\n'.repeat(10_500);
    await w.get('[role=grid]').trigger('paste', { clipboardData: { getData: () => bulkText } });
    await flushPromises();
    const changeCall = call.mock.calls.find(([, p]) => p.kind === 'table.change')?.[1];
    expect(changeCall.params).toMatchObject({
      operation: 'paste',
      row: 1,
      column: 1,
      formulas: false,
    });
  } finally {
    w.unmount();
  }
});

it('says that a workbook is opening until it takes keys', async () => {
  const w = await openCell('Cork');
  w.unmount();
  const usual = call.getMockImplementation()!;
  let found = (_: null) => {};
  call.mockImplementation((name, ask) => (ask.kind === 'sheet.draft' ? new Promise((done) => (found = done)) : usual(name, ask)));
  const slow = mount(LargeWorkbook, {
    props: { file: { name: 'List.xlsx', bytes: 900, handle: 'slow', revision: 'y', info: null, error: null } },
  });
  await flushPromises();
  const said = () => slow.get('[role=status]').text();
  // The rows are there, but a recovery copy could still replace them.
  expect(slow.text()).toContain('Cork');
  expect(said()).toBe('Opening…');
  for (let i = 0; i < 3; i++) {
    found(null);
    await flushPromises();
  }
  expect(said()).toBe('Saved');
  slow.unmount();
});

it('offers the recovery copy at once when the program that held the changes ended', async () => {
  const w = await openCell('Cork', null, 'tab');
  const usual = call.getMockImplementation()!;
  const kept = new Map<string, unknown>();
  let gone = false;
  call.mockImplementation(async (name, ask) => {
    const { act, sheet, revision, ...data } = ask.params;
    if (ask.kind === 'sheet.draft') {
      if (act === 'save') kept.set(sheet, data);
      else if (act === 'clear') kept.delete(sheet);
      return act === 'read' ? (kept.get(sheet) ?? null) : true;
    }
    if (gone && revision) throw new AppError({ code: 'invalidRequest', detail: 'The workbook session changed. Reopen it.' });
    if (ask.kind === 'table.draft')
      return { version: ask.params.version, edits: [{ row: 1, column: 1, kind: 'text', value: 'Dublin' }], steps: [] };
    return usual(name, ask);
  });
  vi.useFakeTimers();
  try {
    await w.get('[role=grid]').trigger('keydown', { key: 'Delete' });
    await vi.advanceTimersByTimeAsync(2000);
    expect(kept.has('List')).toBe(true);
    gone = true;
    await w.get('[role=grid]').trigger('keydown', { key: 'Delete' });
    await vi.advanceTimersByTimeAsync(2000);
    expect(w.text()).toContain('Restore workbook edits?');
    expect(kept.has('List')).toBe(true);
    w.unmount();
    await vi.advanceTimersByTimeAsync(100);
    expect(kept.has('List')).toBe(true);
  } finally {
    vi.useRealTimers();
  }
});

it('keeps the edits when one of them overtakes a slow read', async () => {
  const w = await openCell('Cork', null, 'tab');
  const usual = call.getMockImplementation()!;
  let revision = 0,
    slow: (() => void) | undefined;
  call.mockImplementation(async (name, ask) => {
    if (ask.kind === 'table.cell' && !slow) {
      await new Promise<void>((done) => (slow = done));
      throw new AppError({ code: 'invalidRequest', detail: 'The workbook session changed. Reopen it.' });
    }
    if (ask.kind === 'sheet.draft') return ask.params.act === 'read' ? null : true;
    const reply = await usual(name, ask);
    return ask.kind === 'table.change' ? { ...reply, revision: ++revision } : reply;
  });
  const asked = (kind: string) => call.mock.calls.filter(([, p]) => p?.kind === kind).length;
  vi.useFakeTimers();
  try {
    await w.get('[role=grid]').trigger('keydown', { key: 'Delete' });
    await vi.advanceTimersByTimeAsync(200);
    expect(slow).toBeDefined();
    await w.get('[role=grid]').trigger('keydown', { key: 'Delete' });
    await vi.advanceTimersByTimeAsync(200);
    const [opened, cells] = [asked('table.open'), asked('table.cell')];
    slow!();
    await vi.advanceTimersByTimeAsync(2000);
    expect(w.text()).not.toContain('had to be read again');
    expect(w.text()).not.toContain('session changed');
    expect(asked('table.open')).toBe(opened);
    // What came too late is asked for again.
    expect(asked('table.cell')).toBeGreaterThan(cells);
  } finally {
    w.unmount();
    vi.useRealTimers();
  }
});
it('keeps a selection for Send to while it looks for a recovery copy, and drops it after an edit', async () => {
  let found: ((draft: null) => void) | undefined;
  const w = await openCell('Cork');
  const usual = call.getMockImplementation()!;
  w.unmount();
  call.mockImplementation((name, ask) =>
    ask.kind === 'sheet.draft' && ask.params.act === 'read' && !found ? new Promise((done) => (found = done)) : usual(name, ask),
  );
  const file = { name: 'List.xlsx', bytes: 9, handle: 'two', revision: 'x', info: null, error: null };
  const open = mount(LargeWorkbook, { props: { file } });
  await flushPromises();
  const offered = () => open.getComponent({ name: 'SendTo' }).props('scope');
  const before = offered();
  expect(before.dirty).toBe(true);
  found!(null);
  await flushPromises();
  expect(before.dirty).toBe(false);
  expect(offered()).toBe(before);
  await open.get('[role=grid]').trigger('keydown', { key: 'Delete' });
  await flushPromises();
  expect(offered()).not.toBe(before);
  expect(offered().dirty).toBe(true);
  open.unmount();
});
