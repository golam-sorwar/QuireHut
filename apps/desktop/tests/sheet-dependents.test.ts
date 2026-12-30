import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import LargeWorkbook from '@/spreadsheet/LargeWorkbook.vue';
import TracePanel from '@/spreadsheet/TracePanel.vue';
import { dependents, type DependentPage, type Scan } from '@/spreadsheet/trace';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

const cell = { column: 1, text: '4', raw: '4', kind: 'number' as const, formula: null, doubtful: false, look: 0 };
const page = { checked: 4, total: 6, skipped: 0, limited: false, hits: ['C8'] };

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
        book: { sheets: [{ name: "Sue's list" }], notices: [] },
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
    if (kind === 'table.find')
      return params.after ? { version, ...page, checked: 6, hits: [], skipped: 1 } : { version, ...page };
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
      { dependentOf: 'A1', after: 0 },
      { dependentOf: 'A1', after: 4 },
    ]);
    expect(w.get('aside').text()).toContain('visible cells on this sheet only');
    expect(w.get('aside').text()).toContain('Partial results');
    expect(w.get('aside').text()).toContain('Skipped 1');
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
      trace: undefined,
      scope: { sourceColumns: [1, 3] },
      read: vi.fn(),
      position: vi.fn(),
      busy: false,
      scan,
    },
  });
}

it('discards a late page on stop, selection change or panel close without asking for another page', async () => {
  for (const how of ['stop', 'select', 'close']) {
    let resolve!: (data: DependentPage) => void;
    const scan = vi.fn(
      () =>
        new Promise<DependentPage>((done) => {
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
      resolve(page);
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
    expect(w.text()).toContain('Checked 4 of 6 cells');
    expect(w.text()).toContain('No matches in the formulas checked');
    await w.get('.btn').trigger('click');
    await flushPromises();
    expect(w.text()).toContain('view changed');
    expect(w.text()).not.toContain('No matches');
    await w.setProps({ address: 'A1:A3' });
    expect(w.find('.btn').exists()).toBe(false);
  } finally {
    w.unmount();
  }
});

it('caps retained links and worker calls and refuses a page that does not advance', async () => {
  const scan = vi.fn<Scan>(async ({ after }) => ({
    ...page,
    checked: after + 60,
    total: 120,
    hits: Array.from({ length: 60 }, (_, i) => `C${i + after + 1}`),
  }));
  const result = await dependents('A1', scan, () => true);
  expect(result?.hits).toHaveLength(100);
  expect(result?.limited).toBe(true);
  expect(result?.hits.at(-1)).toBe('C100');
  const short = await dependents(
    'A1',
    async ({ after }) => ({ ...page, total: 500, checked: after + 1, hits: [] }),
    () => true,
  );
  expect(short).toMatchObject({ checked: 256, limited: true });
  await expect(
    dependents(
      'A1',
      async () => page,
      () => true,
    ),
  ).rejects.toThrow('view changed');
});
