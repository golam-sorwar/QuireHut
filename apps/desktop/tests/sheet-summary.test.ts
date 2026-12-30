import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import LargeWorkbook from '@/spreadsheet/LargeWorkbook.vue';
import SummaryPanel from '@/spreadsheet/SummaryPanel.vue';
import type { Config } from '@/spreadsheet/summary';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const pivot = {
  count: 1000000,
  skipped: 0,
  columns: ['paid', 'open'],
  rows: [
    { label: 'Cork', values: [100, 20], total: 120 },
    { label: 'Limerick', values: [30, 10], total: 40 },
  ],
  totals: [130, 30],
  total: 160,
};
const clear: (() => void)[] = [];
afterEach(() => {
  clear.splice(0).forEach((f) => f());
  call.mockReset();
  try {
    localStorage.removeItem('quirehut.summaryPanelWidth');
  } catch {
    /* ignore */
  }
});
it('shows the summary and chart of the current million-row view, then drills into one value without copying the rows', async () => {
  call.mockImplementation(async (_, { kind, params }) => {
    const { version } = params;
    if (['table.open', 'table.preview'].includes(kind))
      return {
        version,
        name: 'Orders',
        book: { sheets: [{ name: 'Orders' }], notices: [] },
        rows: kind === 'table.open' ? 1000001 : 10,
        heading: 1,
        columns: 3,
        sourceColumns: [1, 2, 3],
        headings: ['campus', 'status', 'total'],
        widths: [],
        notices: [],
        looks: [],
      };
    if (kind === 'table.window')
      return {
        version,
        data: params.rows.map((r: number) => ({
          row: r,
          source: r,
          values: r === 1 ? ['campus', 'status', 'total'] : ['Cork', 'paid', '10'],
          styles: [],
        })),
      };
    if (kind === 'table.summary') return { version, ...pivot };
    if (kind === 'table.view') return { version, rows: params.query.filters.length ? 11 : 1000001, heading: 1 };
    return { version };
  });
  const w = mount(LargeWorkbook, {
    props: { file: { name: 'Orders.csv', bytes: 90000000, handle: 'one', revision: 'x', info: null, error: null } },
  });
  clear.push(() => w.unmount());
  await flushPromises();
  const click = async (label: string) => {
    await w
      .findAll('button')
      .find((b) => b.text().trim() === label || b.attributes('aria-label') === label)!
      .trigger('click');
    await flushPromises();
  };
  await click('Summary');
  const command = call.mock.calls.find(([, p]) => p.kind === 'table.summary')?.[1];
  expect(command.params.config).toMatchObject({ rows: 1, columns: 2, values: 3, calc: 'sum' });
  expect(command.params.data).toBeUndefined();
  expect(w.get('aside table').text()).toContain('160');
  expect(w.find('aside [role=img]').exists()).toBe(true);
  await click('100');
  expect(call.mock.calls.find(([, p]) => p.kind === 'table.view')?.[1].params.query.filters).toEqual([
    { col: 1, op: 'display', value: 'Cork' },
    { col: 2, op: 'display', value: 'paid' },
  ]);
  expect(w.get('[role=grid]').attributes('aria-rowcount')).toBe('12');
  await click('Back to summary');
  expect(w.get('[role=grid]').attributes('aria-rowcount')).toBe('1000002');
});
it('warns when a total combines currency groups without converting them', async () => {
  const run = vi.fn().mockResolvedValue({ ...pivot, columns: ['EUR', 'USD'], mixedCurrencies: true });
  const initial: Config = { rows: 1, columns: 2, values: 3, calc: 'sum', period: 'display' };
  const w = mount(SummaryPanel, { props: { title: 'Summary', headings: ['campus', 'Currency', 'total'], initial, run } });
  clear.push(() => w.unmount());
  await flushPromises();
  expect(w.text()).toContain('Currencies are not converted');
  await w.get('select[aria-label="Calculation"]').setValue('count');
  await flushPromises();
  expect(w.text()).not.toContain('Currencies are not converted');
  await w.get('.add').trigger('click');
  await flushPromises();
  expect(w.text()).toContain('Currencies are not converted');
});

it('checks the currencies of the filtered amounts even when grouping by ID or showing one total', async () => {
  const run = vi
    .fn()
    .mockResolvedValueOnce({ ...pivot, mixedCurrencies: true })
    .mockResolvedValue({ ...pivot, count: 3, mixedCurrencies: false });
  const w = mount(SummaryPanel, { props: { title: 'Summary', headings: ['ID', ' Currency Code ', 'Amount'], run } });
  clear.push(() => w.unmount());
  await flushPromises();
  expect(w.text()).toContain('Currencies are not converted');
  await w.setProps({ scope: { currency: 'USD' } });
  await flushPromises();
  expect(w.text()).not.toContain('Currencies are not converted');
  await w.get('[aria-label="Summary rows"]').setValue('0');
  await flushPromises();
  expect(w.text()).not.toContain('Currencies are not converted');
  expect(run).toHaveBeenCalledTimes(3);
  expect(run.mock.lastCall?.[0]).toMatchObject({ rows: 0, columns: 0, currencyColumn: 2 });
});

it('recalculates after an option changes, ignoring the previous response', async () => {
  let finish!: (v: typeof pivot) => void;
  const run = vi
    .fn()
    .mockImplementationOnce(
      () =>
        new Promise((r) => {
          finish = r;
        }),
    )
    .mockResolvedValue({ ...pivot, total: 55 });
  const w = mount(SummaryPanel, { props: { title: 'Summary', headings: ['campus', 'status', 'total'], run } });
  clear.push(() => w.unmount());
  await flushPromises();
  await w.get('select[aria-label="Calculation"]').setValue('average');
  await flushPromises();
  finish(pivot);
  await flushPromises();
  expect(w.get('tfoot').text()).toContain('55');
  expect(w.get('tfoot').text()).not.toContain('160');
});

it('shows several values side by side, also groups that only one of them has', async () => {
  const run = vi.fn(async (c: Config) => {
    if (c.calc === 'sum') return pivot;
    const rows = [
      { label: 'Limerick', values: [75, 25], total: 100 },
      { label: 'Kerry', values: [null, 100], total: 100 },
    ];
    return { ...pivot, columns: ['paid', 'open'], rows, totals: [81.25, 18.75], total: 100 };
  });
  const w = mount(SummaryPanel, { props: { title: 'Summary', headings: ['campus', 'status', 'total'], run } });
  clear.push(() => w.unmount());
  await flushPromises();
  await w.get('.add').trigger('click');
  await w.get('[aria-label="Calculation of value 2"]').setValue('shareRow');
  await flushPromises();
  expect(run.mock.lastCall?.[0]).toMatchObject({ rows: 1, columns: 2, values: 3, calc: 'shareRow' });
  expect(run.mock.lastCall?.[0].more).toBeUndefined();
  const heads = w.findAll('thead th').map((t) => t.text());
  expect(heads).toEqual([
    'campus',
    'paid · Sum of total',
    'paid · % total',
    'open · Sum of total',
    'open · % total',
    'Total · Sum of total',
    'Total · % total',
  ]);
  const lines = w.findAll('tbody tr').map((t) => t.findAll('th, td').map((c) => c.text()));
  expect(lines).toEqual([
    ['Cork', '100', '—', '20', '—', '120', '—'],
    ['Limerick', '30', '75%', '10', '25%', '40', '100%'],
    ['Kerry', '—', '—', '—', '100%', '—', '100%'],
  ]);
  expect(w.get('tfoot').text()).toContain('81.25%');
  await w.get('button[aria-label="Show rows for Limerick, paid · % total, 75%"]').trigger('click');
  expect(w.emitted('detail')?.[0]).toEqual([
    { config: { rows: 1, columns: 2, values: 3, calc: 'sum', period: 'display' }, row: 'Limerick', column: 'paid' },
  ]);
  await w.get('[aria-label="Remove value 2"]').trigger('click');
  await flushPromises();
  expect(w.findAll('thead th').map((t) => t.text())).toEqual(['campus', 'paid', 'open', 'Total']);
});

it('projects only filtered visible fields from a pasted table and restores it after drill down', async () => {
  const { default: Screen } = await import('@/spreadsheet/WorkbookScreen.vue');
  const { sheetView, plainSheet } = await import('@/spreadsheet/view');
  const { sheet, book } = await import('./workspace-examples');
  const table = {
    sourceName: 'Sample',
    sourceKind: 'clipboard' as const,
    headers: ['campus', 'status', 'total', 'private', 'CCY'],
    rows: [
      { sourceRow: 2, cells: ['Cork', 'paid', '120', 'secret', 'EUR'] },
      { sourceRow: 4, cells: ['Kerry', 'paid', '77', 'secret', 'USD'] },
      { sourceRow: 8, cells: ['Limerick', 'paid', '40', 'secret', 'EUR'] },
    ],
    sheetName: null,
    availableSheets: [],
    delimiter: null,
    dateConvention: 'ymd',
    encoding: 'utf-8',
    warnings: [],
    columns: [],
  };
  const v = sheetView(
    'summary',
    null,
    book,
    { name: sheet.name, rows: 8, columns: 5, hidden: false },
    plainSheet(table, sheet.name),
    undefined,
    table,
  );
  v.order = [1, 8, 2];
  call.mockImplementation(async (_, { params }) => (params.detail ? { matches: [1] } : pivot));
  const w = mount(Screen, { props: { view: v } });
  clear.push(() => w.unmount());
  const click = async (label: string) => {
    await w
      .findAll('button')
      .find((b) => b.text().trim() === label || b.attributes('aria-label') === label)!
      .trigger('click');
    await flushPromises();
  };
  await click('Summary');
  const p = call.mock.calls.find(([, p]) => p.kind === 'sheet.aggregate')?.[1];
  expect(p.params.config.currencyColumn).toBe(5);
  expect(p.params.data).toEqual([
    ['Limerick', 'paid', '40', 'EUR'],
    ['Cork', 'paid', '120', 'EUR'],
  ]);
  await click('100');
  expect(v.rows).toEqual([1, 2]);
  await click('Back to summary');
  expect(v.rows).toEqual([1, 8, 2]);
});
it('saves the chart as a static SVG with an escaped title and protects the source', async () => {
  const { default: Chart } = await import('@/spreadsheet/SummaryChart.vue');
  const { suggest } = await import('@/spreadsheet/summary');
  const config = suggest(['order_id', 'campus', 'qty', 'price', 'status', 'total']);
  expect(config.values).toBe(6);
  const w = mount(Chart, {
    props: { data: pivot, config, edit: true, title: 'Sales <script>alert(1)</script>', handle: 'source', name: 'January.xlsx' },
  });
  clear.push(() => w.unmount());
  call.mockResolvedValueOnce({ grant: 'picture' }).mockResolvedValueOnce({ bytes: 812 });
  await w.get('button').trigger('click');
  await flushPromises();
  expect(call.mock.calls[0]).toEqual(['pickSave', { name: 'January-chart.svg' }]);
  const save = call.mock.calls[1]![1];
  expect(save).toMatchObject({ handles: ['source'], saveGrant: 'picture', kind: 'devtools.save' });
  expect(save.params.content).not.toContain('<script>');
  expect(save.params.content).toContain('&lt;script&gt;');
  expect(save.params.content).toContain('Cork');
});

it('recalculates after the visible view changes and refuses a superseded save dialog', async () => {
  const compute = vi.fn().mockResolvedValue({ ...pivot, sample: [{ row: 2, value: 2 }] });
  const w = mount(SummaryPanel, {
    props: {
      title: 'Summary',
      headings: ['ID', 'Qty'],
      initial: {
        rows: 0,
        columns: 0,
        values: -1,
        period: 'display',
        calc: 'sum',
        calculated: { name: 'Double', expression: '=B2*2' },
      },
      scope: { rows: 1 },
      compute,
      run: vi.fn(),
    },
  });
  clear.push(() => w.unmount());
  await flushPromises();
  expect(compute).toHaveBeenCalledTimes(1);
  let choose!: (v: { grant: string }) => void;
  call.mockImplementationOnce(() => new Promise((r) => (choose = r)));
  await w.get('.calculation .primary').trigger('click');
  await w.setProps({ scope: { rows: 2 } });
  await flushPromises();
  choose({ grant: 'old' });
  await flushPromises();
  expect(compute).toHaveBeenCalledTimes(2);
  expect(compute.mock.calls.every((args) => args.length === 2)).toBe(true);
});

it('links and refreshes the same source cells with the original separator', async () => {
  const { readTable } = await import('@/lib/sendTo/linkedTable');
  const { decodeLink } = await import('@/notes/links/place');
  const place = {
    version: 1,
    key: 'fe8d8800-12e0-4cc7-92a1-001122334455',
    id: 'a'.repeat(32),
    name: 'Group.csv',
    cells: 'A2',
    reading: { delimiter: ';', encoding: 'utf-8' },
    table: [['private']],
  };
  const link = decodeLink(JSON.stringify(place))!;
  expect(link.reading).toEqual(place.reading);
  expect(decodeLink(JSON.stringify({ ...place, reading: { ...place.reading, path: 'untrusted' } }))).toBeUndefined();
  call.mockResolvedValueOnce({ rows: [['private']] }).mockResolvedValueOnce(null);
  const file = { handle: 'chosen' } as import('@/bindings/OpenedFile').OpenedFile;
  await readTable(file, undefined, link.cells, true, link.reading);
  expect(call).toHaveBeenLastCalledWith('runTool', expect.objectContaining({ kind: 'table.close', handles: ['chosen'] }));
  expect(call).toHaveBeenCalledWith(
    'runTool',
    expect.objectContaining({
      kind: 'table.link',
      params: expect.objectContaining({ options: place.reading, row: 2, column: 1 }),
    }),
  );
});

it('resizes the summary panel horizontally with keyboard and drag, clamped for 900x600 and 1024x640, and keeps table values intact', async () => {
  const { SUMMARY_DEFAULT_WIDTH, SUMMARY_MAX_WIDTH, SUMMARY_MIN_WIDTH, clampSummaryWidth } =
    await import('@/spreadsheet/summary');
  expect(clampSummaryWidth(100, 900)).toBe(SUMMARY_MIN_WIDTH);
  expect(clampSummaryWidth(900, 900)).toBe(620);
  expect(clampSummaryWidth(1000, 1024)).toBe(SUMMARY_MAX_WIDTH);
  expect(clampSummaryWidth(Number.NaN, 1024)).toBe(SUMMARY_DEFAULT_WIDTH);

  const w = mount(SummaryPanel, {
    attachTo: document.body,
    props: {
      title: 'Summary',
      headings: ['campus', 'status', 'total'],
      run: vi.fn().mockResolvedValue({
        ...pivot,
        columns: ['paid', 'pending', 'overdue', 'refunded'],
        rows: [{ label: 'Very long campus name', values: [12345678.9, 234567.89, 99999.12, 10], total: 12680255.91 }],
        totals: [12345678.9, 234567.89, 99999.12, 10],
        total: 12680255.91,
      }),
    },
  });
  clear.push(() => w.unmount());
  await flushPromises();

  const handle = w.get('[role=separator]');
  expect(handle.attributes()).toMatchObject({
    'aria-orientation': 'vertical',
    'aria-label': 'Resize summary panel',
    title: 'Drag or use left and right arrows to resize',
    tabindex: '0',
    'aria-valuemin': String(SUMMARY_MIN_WIDTH),
  });

  const before = Number(handle.attributes('aria-valuenow'));
  await handle.trigger('keydown', { key: 'ArrowLeft' });
  expect(Number(handle.attributes('aria-valuenow'))).toBe(before + 24);
  await handle.trigger('keydown', { key: 'ArrowRight', shiftKey: true });
  expect(Number(handle.attributes('aria-valuenow'))).toBe(Math.max(SUMMARY_MIN_WIDTH, before + 24 - 64));
  await handle.trigger('keydown', { key: 'Home' });
  expect(Number(handle.attributes('aria-valuenow'))).toBe(SUMMARY_MIN_WIDTH);
  await handle.trigger('keydown', { key: 'End' });
  const max = Number(handle.attributes('aria-valuemax'));
  expect(Number(handle.attributes('aria-valuenow'))).toBe(max);

  // Pointer drag moves the left border left to widen the panel.
  await handle.trigger('keydown', { key: 'Home' });
  await handle.trigger('pointerdown', { button: 0, clientX: 600 });
  window.dispatchEvent(new MouseEvent('pointermove', { clientX: 480 }));
  window.dispatchEvent(new MouseEvent('pointerup'));
  await flushPromises();
  expect(Number(handle.attributes('aria-valuenow'))).toBe(SUMMARY_MIN_WIDTH + 120);

  // Table headers carry full titles and footer drill-down buttons expose accessible names.
  expect(w.get('thead th:first-child').attributes('title')).toBe('campus');
  expect(w.get('tbody th').attributes('title')).toBe('Very long campus name');
  expect(w.get('tfoot td button').attributes('aria-label')).toContain('Show rows for Total, paid');
  expect(w.get('.matrix').classes()).toContain('scroll');
  expect(w.get('tfoot td:last-child').attributes('title')).toBe('12680255.91');
});
