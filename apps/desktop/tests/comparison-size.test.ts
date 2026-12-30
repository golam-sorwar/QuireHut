import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import * as bridge from '@/lib/bridge';
import { compareWork, comparisonFits, rowsWork } from '@/lib/comparisonSize';
import { defaultReconcileOptions, suggestMappings, type DataTable, type ReconcileReport } from '@/lib/data';
import DataStudio from '@/views/DataStudio.vue';
import compared from './fixtures/data-review-compared.json';

afterEach(() => vi.restoreAllMocks());

function table(rows: number, heading = 'text'): DataTable {
  return {
    sourceName: 'rows.csv',
    sourceKind: 'csv',
    sheetName: null,
    availableSheets: [],
    delimiter: ',',
    encoding: 'utf-8',
    dateConvention: 'ymd',
    headers: ['id', heading],
    columns: [],
    rows: Array.from({ length: rows }, (_, i) => ({ sourceRow: i + 2, cells: [String(i), 'x'] })),
    warnings: [],
  };
}

async function compare(data: DataTable) {
  const w = mount(DataStudio, { props: { initialLeft: data, initialRight: data } });
  const button = (name: string) => w.findAll('button').find((b) => b.text() === name)!;
  await button('2. Match columns').trigger('click');
  await button('Compare tables').trigger('click');
  await flushPromises();
  return { w, button };
}

it('counts the encoded request exactly across chunks, including formulas, control characters and Unicode', async () => {
  const leftTable = table(257);
  const rightTable = table(1);
  for (const row of leftTable.rows) row.formulas = [null, '="\n\t₹🍐"'.repeat(50)];
  const options = defaultReconcileOptions(suggestMappings(leftTable.headers, rightTable.headers));
  const job = { leftTable, rightTable, options, comparison: crypto.randomUUID() };
  const params = { ...job, leftOptions: {}, rightOptions: {} };
  const wire = { ask: 'runTool', kind: 'data.reconcile', inputs: [], params, out: null };
  const size = Buffer.byteLength(JSON.stringify(wire));
  const { signal } = new AbortController();
  expect(await comparisonFits(job, signal, size)).toBe(true);
  expect(await comparisonFits(job, signal, size - 1)).toBe(false);
});

it('counts the reviewed report, not the original input size, before exporting', async () => {
  const params = { format: 'csv', report: compared as ReconcileReport };
  const wire = { ask: 'runTool', kind: 'data.export', inputs: [], params, out: '' };
  const size = Buffer.byteLength(JSON.stringify(wire));
  const { signal } = new AbortController();
  expect(await comparisonFits(params, signal, size)).toBe(true);
  expect(await comparisonFits(params, signal, size - 1)).toBe(false);
});

it('counts only provably distinct keys, including when a rule can merge them', async () => {
  const data = table(256);
  data.rows.forEach((row, i) => (row.cells[0] = i.toString(2).padStart(8, '0').replaceAll('1', 'A').replaceAll('0', 'a')));
  const options = defaultReconcileOptions(suggestMappings(data.headers, data.headers));
  const job = { leftTable: data, rightTable: data, options };
  const { signal } = new AbortController();
  expect(await comparisonFits(job, signal, 70_000)).toBe(false);
  expect(await comparisonFits({ ...job, comparison: 'paged' }, signal, 70_000)).toBe(true);
  options.ignoreCase = true;
  expect(await comparisonFits(job, signal, 70_000)).toBe(true);
  options.ignoreCase = false;
  for (const row of data.rows) row.cells[0] = 'same';
  expect(await comparisonFits(job, signal, 70_000)).toBe(true);
});

it('stops checking between chunks without dispatching a comparison', async () => {
  const data = table(512);
  const options = defaultReconcileOptions(suggestMappings(data.headers, data.headers));
  const controller = new AbortController();
  let time = 0;
  vi.spyOn(performance, 'now').mockImplementation(() => (time += 10));
  const check = comparisonFits({ leftTable: data, rightTable: data, options }, controller.signal);
  controller.abort();
  expect(await check).toBe(false);
});

it('accepts a report above one frame but rejects repeated headings above the retained report limit', async () => {
  const data = table(2048, 'x'.repeat(16384));
  const options = defaultReconcileOptions(suggestMappings(data.headers, data.headers));
  const job = { leftTable: data, rightTable: data, options };
  const { signal } = new AbortController();
  expect(await comparisonFits(job, signal)).toBe(false);
  expect(await comparisonFits({ ...job, comparison: 'paged' }, signal)).toBe(true);
  const send = vi.spyOn(bridge, 'call').mockResolvedValue(compared);
  const { w, button } = await compare(table(8192, 'x'.repeat(16384)));
  expect(send).not.toHaveBeenCalledWith('runTool', expect.anything());
  expect(w.get('[role="alert"]').text()).toMatch(/remove.*columns|split.*tables/i);
  expect(button('Compare tables').attributes('disabled')).toBeUndefined();
  expect(button('4. Save').attributes('disabled')).toBeDefined();
  w.unmount();
});

it('keeps the next action visible when the differences push the final reply over the limit', async () => {
  vi.spyOn(bridge, 'call').mockRejectedValue({ code: 'invalidRequest', detail: 'this comparison is too large' });
  const { w, button } = await compare(table(2));
  expect(w.get('[role="alert"]').text()).toMatch(/remove.*columns|split.*tables/i);
  expect(button('4. Save').attributes('disabled')).toBeDefined();
  w.unmount();
});

it('discards a late comparison after Cancel and lets the next comparison finish', async () => {
  let finish!: (report: ReconcileReport) => void;
  const pending = new Promise<ReconcileReport>((resolve) => (finish = resolve));
  const send = vi.spyOn(bridge, 'call').mockReturnValueOnce(pending).mockResolvedValue(compared);
  const { w, button } = await compare(table(2));
  expect(send).toHaveBeenCalledWith('runTool', expect.objectContaining({ kind: 'data.reconcile' }));
  await button('Cancel').trigger('click');
  expect(button('Compare tables').attributes('disabled')).toBeUndefined();
  expect(w.text()).toContain('cancelled');
  await button('Compare tables').trigger('click');
  await flushPromises();
  expect(w.text()).toContain('Accounted10/10');
  finish({ ...(compared as ReconcileReport), summary: { ...compared.summary, leftTotalRows: 400 } });
  await flushPromises();
  expect(w.text()).toContain('Accounted10/10');
  w.unmount();
});

function pagedBridge(save = Promise.resolve({})) {
  type Run = { kind: string; params: { comparison: string; index?: number } };
  const jobs: Run[] = [];
  const page = (index: number) => ({
    page: { index, count: 2, start: index, total: 2 },
    entries: [compared.entries[index]],
  });
  vi.spyOn(bridge, 'call').mockImplementation((async (name: string, args?: unknown) => {
    if (name === 'pickSave') return { name: 'results.json', grant: 'out' };
    if (name !== 'runTool') return null;
    const job = args as Run;
    jobs.push(job);
    if (job.kind === 'data.reconcile') return { ...compared, ...page(0) };
    if (job.kind === 'data.page') return page(job.params.index!);
    if (job.kind === 'data.export') return save;
    return null;
  }) as typeof bridge.call);
  return jobs;
}

it('replaces a read-only page without changing totals and exports by session rather than by visible entries', async () => {
  const jobs = pagedBridge();
  const { w, button } = await compare(table(2));
  const { comparison } = jobs[0]!.params;
  expect(comparison).toBeTruthy();
  expect(w.text()).toContain('Entries 1–1 of 2');
  expect(button('Previous page').attributes('disabled')).toBeDefined();
  expect(w.find('.decision-bar').exists()).toBe(false);
  expect(w.find('[aria-label="Filter entries"]').exists()).toBe(false);
  await button('Next page').trigger('click');
  await flushPromises();
  expect(jobs.at(-1)?.params).toEqual({ comparison, index: 1 });
  expect(w.text()).toContain('Entries 2–2 of 2');
  expect(w.text()).toContain('Accounted10/10');
  expect(button('Next page').attributes('disabled')).toBeDefined();
  const field = w.get<HTMLInputElement>('[aria-label="Results page"]');
  await field.setValue('3');
  expect(field.element.value).toBe('2');
  await field.setValue('1');
  await flushPromises();
  expect(jobs.at(-1)?.params).toEqual({ comparison, index: 0 });
  await button('4. Save').trigger('click');
  await button('Save JSON report').trigger('click');
  await flushPromises();
  expect(jobs.at(-1)).toMatchObject({ kind: 'data.export', saveGrant: 'out' });
  expect(jobs.at(-1)?.params).toEqual({ format: 'json', comparison });
  w.unmount();
  expect(jobs.at(-1)).toMatchObject({ kind: 'data.closeComparison', params: { comparison } });
});

it('cancels only the exporting comparison and never offers its abandoned page for saving again', async () => {
  let stop!: () => void;
  const jobs = pagedBridge(new Promise((_, reject) => (stop = () => reject({ code: 'cancelled' }))));
  const first = await compare(table(2));
  const other = await compare(table(2));
  expect(jobs[0]!.params.comparison).not.toBe(jobs[1]!.params.comparison);
  await first.button('4. Save').trigger('click');
  await first.button('Save JSON report').trigger('click');
  await flushPromises();
  await first.button('Cancel').trigger('click');
  stop();
  await flushPromises();
  expect(jobs.at(-1)).toMatchObject({ kind: 'data.closeComparison', params: { comparison: jobs[0]!.params.comparison } });
  expect(first.button('4. Save').attributes('disabled')).toBeDefined();
  expect(first.w.text()).toContain('Compare again');
  expect(other.button('4. Save').attributes('disabled')).toBeUndefined();
  first.w.unmount();
  other.w.unmount();
});

it('says how much work a comparison may be before it starts', () => {
  const small = table(2);
  const medium = table(6_000);
  const large = table(60_000);
  expect(compareWork(small, small)).toBe('about 4 rows');
  expect(compareWork(medium, medium)).toBe('about 12,000 rows · may take a moment');
  expect(compareWork(large, large)).toBe('about 120,000 rows · may take a minute');
  expect(rowsWork(9_999)).toBe('about 9,999 rows');
  expect(rowsWork(10_000)).toBe('about 10,000 rows · may take a moment');
});

it('shows the row count and plain time words while a large comparison is checked', async () => {
  let time = 0;
  vi.spyOn(performance, 'now').mockImplementation(() => (time += 10));
  const send = vi.spyOn(bridge, 'call').mockResolvedValue(compared);
  const w = mount(DataStudio, { props: { initialLeft: table(60_000), initialRight: table(60_000) } });
  const button = (name: string) => w.findAll('button').find((b) => b.text() === name)!;
  await button('2. Match columns').trigger('click');
  await button('Compare tables').trigger('click');
  expect(w.get('.busy-pill').text()).toContain('about 120,000 rows · may take a minute');
  await vi.waitFor(() => expect(send).toHaveBeenCalledWith('runTool', expect.anything()), { timeout: 15_000 });
  await flushPromises();
  w.unmount();
  await flushPromises();
  // The clock above asks for a pause after every 256 rows, and each one takes about 16 ms on Windows.
}, 20_000);
