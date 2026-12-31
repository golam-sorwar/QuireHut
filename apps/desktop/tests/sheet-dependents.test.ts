import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import LargeWorkbook from '@/spreadsheet/LargeWorkbook.vue';
import TracePanel from '@/spreadsheet/TracePanel.vue';
import { dependents, type Scan, type UsesPage } from '@/spreadsheet/trace';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

const cell = { column: 1, text: '4', raw: '4', kind: 'number' as const, formula: null, doubtful: false, look: 0 };
const page: UsesPage = { checked: 4, total: 6, skipped: 0, limited: false, hits: ['C8'], sheet: 'List', sheets: 1, next: null };

it('scans only on request from an ordinary cell and goes to a source address through the current view', async () => {
  const rows = [1, 8, 3];
  call.mockImplementation(async (_, { kind, params }) => {
    const { version } = params;
    if (kind === 'table.preview' || kind === 'table.open')
      return {
        version,
        rows: 3,
        columns: 2,
        name: "Sue's list",
        heading: 1,
        sourceColumns: [1, 3],
        book: { sheets: [{ name: "Sue's list" }, { name: 'Old', hidden: true }], notices: [] },
        widths: [],
        notices: [],
        looks: [],
      };
    if (kind === 'table.position') return { version, row: rows.indexOf(params.source) + 1 };
    if (kind === 'table.cell') return { version, source: rows[params.row - 1], cell };
    if (kind === 'table.window')
      return {
        version,
        data: params.rows.map((row: number) => ({ row, source: rows[row - 1], values: ['4', '8'], styles: [] })),
      };
    if (kind === 'table.find') {
      const { sheet, after } = params.uses;
      const own = { version, ...page, sheets: 2, sheet: "Sue's list" };
      if (sheet) return { ...own, sheet: 'Old', hits: ['D2'], checked: 3, total: 3 };
      if (after) return { ...own, checked: 6, hits: [], skipped: 1, next: { sheet: 1, after: 0 } };
      return { ...own, next: { sheet: 0, after: 4 } };
    }
    return { version };
  });
  const w = mount(LargeWorkbook, {
    props: { file: { name: 'List.xlsx', bytes: 2000, handle: 'one', revision: 'x', info: null, error: null } },
  });
  const click = async (label: string) => {
    const button = w.findAll('button').find((b) => b.text().trim() === label || b.attributes('aria-label') === label);
    expect(button, label).toBeDefined();
    await button!.trigger('click');
    await flushPromises();
  };
  try {
    await flushPromises();
    await click('Data');
    await click('Trace formula');
    const requests = () => call.mock.calls.filter(([, p]) => p.kind === 'table.find').map(([, p]) => p.params);
    expect(requests()).toEqual([]);
    await click('Find formulas that use A1');
    expect(requests()).toMatchObject([
      { uses: { address: 'A1', sheet: 0, after: 0 } },
      { uses: { address: 'A1', sheet: 0, after: 4 } },
      { uses: { address: 'A1', sheet: 1, after: 0 } },
    ]);
    expect(w.get('aside').text()).toContain('Checked 9 formulas in the whole workbook');
    expect(w.get('aside').text()).toContain('Old · Hidden · 1');
    expect(w.get('aside').text()).toContain('Go to Old · D2');
    expect(w.get('aside').text()).toContain('Partial results');
    expect(w.get('aside').text()).toContain('1 long or unsupported formula could not be checked');
    await click('Go to C8');
    expect(w.get('[role=grid] [role=status]').text()).toContain('C8, 1 cell selected');
    expect(w.get('[role=row][aria-rowindex="3"] [aria-colindex="3"]').attributes('aria-selected')).toBe('true');
    expect(call.mock.calls.some(([, p]) => p.kind === 'table.change')).toBe(false);
  } finally {
    w.unmount();
  }
});

function panel(scan: Scan) {
  return mount(TracePanel, {
    props: {
      address: 'A1',
      cell,
      sheet: 'List',
      tabs: [{ name: 'List', source: 'List', hidden: false }],
      trace: undefined,
      scope: {},
      inputs: vi.fn(),
      busy: false,
      scan,
    },
  });
}

it('discards a late page on stop, selection change or panel close without asking for another page', async () => {
  for (const how of ['stop', 'select', 'close']) {
    let resolve!: (data: UsesPage) => void;
    const scan = vi.fn(
      () =>
        new Promise<UsesPage>((done) => {
          resolve = done;
        }),
    );
    const w = panel(scan);
    try {
      await w.get('.btn').trigger('click');
      expect(w.text()).toContain('Stop checking');
      if (how === 'stop') await w.get('.btn').trigger('click');
      if (how === 'select') await w.setProps({ address: 'C3' });
      if (how === 'close') w.unmount();
      resolve({ ...page, next: { sheet: 0, after: 4 } });
      await flushPromises();
      expect(scan).toHaveBeenCalledOnce();
      if (how !== 'close') {
        expect(w.text()).not.toContain('Go to');
        expect(w.text()).toContain(how === 'stop' ? 'Stopped checking' : 'Find formulas that use C3');
      }
    } finally {
      if (how !== 'close') w.unmount();
    }
  }
});

it('distinguishes a limited scan without matches from a stale or failed request', async () => {
  const scan = vi
    .fn<Scan>()
    .mockResolvedValueOnce({ ...page, limited: true, hits: [] })
    .mockResolvedValueOnce(undefined);
  const w = panel(scan);
  try {
    await w.get('.btn').trigger('click');
    await flushPromises();
    expect(w.text()).toContain('Partial results');
    expect(w.text()).toContain('Only the first 5,000,000 formulas of a sheet are checked. “List” has more.');
    expect(w.text()).toContain('No matches in the formulas checked');
    await w.get('.btn').trigger('click');
    await flushPromises();
    expect(w.text()).toContain('workbook changed');
    expect(w.text()).not.toContain('No matches');
    await w.setProps({ address: 'A1:A3' });
    expect(w.find('.btn').exists()).toBe(false);
  } finally {
    w.unmount();
  }
});

it('goes through every sheet, counts all matches, keeps a bounded number of links and refuses to go in circles', async () => {
  const scan = vi.fn<Scan>(async ({ uses: { sheet, after } }) => ({
    ...page,
    sheet: 'S' + sheet,
    sheets: 3,
    checked: after + 400,
    total: 800,
    unread: sheet === 2,
    hits: sheet === 2 ? [] : Array.from({ length: 300 }, (_, i) => `C${i + after + 1}`),
    next: sheet === 2 ? null : after ? { sheet: sheet + 1, after: 0 } : { sheet, after: 400 },
  }));
  const result = await dependents('A1', scan, () => true);
  expect(scan).toHaveBeenCalledTimes(5);
  expect(result).toMatchObject({ count: 1200, shown: 500, checked: 2000, unread: ['S2'] });
  expect(result?.sheets.map((s) => [s.name, s.count, s.hits.length])).toEqual([
    ['S0', 600, 500],
    ['S1', 600, 0],
  ]);
  for (const next of [
    { sheet: 0, after: 0 },
    { sheet: 2, after: 0 },
  ])
    await expect(
      dependents(
        'A1',
        async () => ({ ...page, next }),
        () => true,
      ),
    ).rejects.toThrow('workbook changed');
});
