import { mount, flushPromises } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { defaults, limit, parse } from '@/lib/studio/document';
import { table } from '@/lib/studio/transform';
import { processDocument } from '@/lib/studio/engine';
import { starting } from '@/spreadsheet/starting';
import Grid from '@/components/studio/Grid.vue';
import JsonStudio from '@/components/studio/JsonStudio.vue';
const { call } = vi.hoisted(() => ({ call: vi.fn() }));
import { activeId, tabs } from '@/lib/store';

vi.mock('@/lib/bridge', () => ({ call }));

afterEach(() => {
  starting.clear();
  tabs.splice(1);
  activeId.value = 'home';
  vi.resetAllMocks();
});

it('keeps the input, file and mode when an API copy is too large in UTF-8', async () => {
  const w = mount(JsonStudio, { props: { initial: 'compare' } });
  const text = '{"keep":1}';
  call.mockResolvedValueOnce([{ name: 'keep.json', handle: 'draft', bytes: text.length }]).mockResolvedValueOnce({ text });
  await w.get('button[aria-label="Open"]').trigger('click');
  await flushPromises();
  expect(w.text()).toContain('keep.json');
  w.vm.inspectResponse(JSON.stringify('é'.repeat(limit / 2)));
  await flushPromises();
  expect((w.get('#u01-input').element as HTMLTextAreaElement).value).toBe(text);
  expect(w.text()).toContain('keep.json');
  expect(w.get('[role="tab"][aria-selected="true"]').text()).toBe('Compare');
  expect(w.get('[data-testid="devtools-status"]').text()).toContain('2 MiB');
  w.unmount();
});

const source =
  '[{"code":"00123","id":12345678901234567890,"email":"original@example.test","total":1.00},{"code":"987","id":1e300,"email":"b@example.test","total":-0}]';
function render() {
  const data = table(parse(source).root, defaults);
  const w = mount(Grid, { props: { data, options: defaults } });
  const click = async (label: string) => {
    const button = w.findAll('button').find((b) => b.text() === label);
    expect(button, label).toBeDefined();
    await button!.trigger('click');
    await flushPromises();
  };
  return { w, click, data };
}
it('passes only the visible columns and filtered rows without a floating point conversion', async () => {
  const { w, click } = render();
  await w.get('input[type="search"]').setValue('00123');
  const selector = w.get('select');
  (selector.element as HTMLSelectElement).selectedIndex = 3;
  await selector.trigger('change');
  call.mockResolvedValueOnce({ name: 'Untitled.xlsx', handle: 'copy' });
  await click('Open in Spreadsheet Studio');
  expect(tabs.at(-1)).toMatchObject({ tool: 'data-studio', files: [{ handle: 'copy' }] });
  const { cells, read } = starting.get('copy')!;
  expect(cells).toEqual([
    ['code', 'id', 'total'],
    ['00123', '12345678901234567890', '1.00'],
  ]);
  expect(cells[1]!.map((v, i) => read(v, i, 1).kind)).toEqual(['text', 'text', 'number']);
  w.unmount();
});
it('keeps field types and absent, null and empty values apart when sorting a nested list', async () => {
  const source = '{"data":{"items":[{"id":"123","amount":12.50,"memo":null},{"id":"001","memo":""},{"id":"122","amount":-0}]}}';
  const result = processDocument({ source, secondary: '', mode: 'Table', options: { ...defaults, scope: 2 } });
  const w = mount(Grid, { props: { data: result.data!, options: defaults } });
  await w.get('thead button').trigger('click');
  expect(w.findAll('tbody tr').map((row) => row.findAll('td').at(-1)!.text())).toEqual(['Empty string', 'Missing', 'null']);
  call.mockResolvedValueOnce({ name: 'Untitled.xlsx', handle: 'nested' });
  await w
    .findAll('button')
    .find((b) => b.text() === 'Open in Spreadsheet Studio')!
    .trigger('click');
  await flushPromises();
  const { cells, read } = starting.get('nested')!;
  expect(cells.slice(1)).toEqual([
    ['001', '', '""'],
    ['122', '-0', ''],
    ['123', '12.50', 'null'],
  ]);
  expect(read('123', 0, 3).kind).toBe('text');
  expect(read('-0', 1, 2).kind).toBe('text');
  expect(read('12.50', 1, 3)).toMatchObject({ kind: 'number', style: { decimals: 2 } });
  w.unmount();
});
it('keeps literal markers distinct from null, empty text and missing fields even with a text override', async () => {
  const literals = ['null', '""', '"null"', 'Missing', 'Empty string', '"quoted"', ' ', ' "text'];
  const items = [{ memo: null }, { memo: '' }, ...literals.map((memo) => ({ memo })), { id: '00123' }, {}];
  const source = JSON.stringify({ data: { items } });
  const options = { ...defaults, scope: 2, nullText: 'N/A' };
  const data = processDocument({ source, secondary: '', mode: 'Table', options }).data!;
  const w = mount(Grid, { props: { data, options } });
  await w.get('input[type="checkbox"]').setValue(true);
  call.mockResolvedValueOnce({ name: 'Untitled.xlsx', handle: 'markers' });
  await w
    .findAll('button')
    .find((b) => b.text() === 'Open in Spreadsheet Studio')!
    .trigger('click');
  await flushPromises();
  const { cells, read } = starting.get('markers')!;
  expect(cells[0]).toEqual(['memo', 'id']);
  const column = cells.slice(1).map(([value]) => value!);
  expect(new Set(column).size).toBe(items.length);
  expect(column.slice(0, 2)).toEqual(['null', '""']);
  expect(column.slice(2, -2).map((value) => JSON.parse(value))).toEqual(literals);
  expect(cells.at(-2)).toEqual(['', '00123']);
  expect(cells.at(-1)).toEqual(['Missing', 'Missing']);
  expect(read(column[2]!, 0, 3)).toMatchObject({ kind: 'text', value: '"null"' });
  expect(w.findAll('tbody tr')[2]!.get('td').text()).toBe('"null"');
  expect(w.vm.exportCsv()).toContain('"N/A"');
  expect(data.rows[2]![0]).toBe('null');
  w.unmount();
});
it('shows only made-up rows, keeps the source available and waits for an explicit local sample request', async () => {
  const { w, click, data } = render();
  await click('Create sample data');
  expect(w.findAll('tbody tr')).toHaveLength(5);
  expect(w.text()).not.toContain('original@example.test');
  expect(w.text()).toContain('sample1@example.test');
  expect(call).not.toHaveBeenCalled();
  call.mockResolvedValueOnce({
    projects: [
      { project: { name: 'First', id: 'a' }, status: { smtpRunning: false } },
      { project: { name: 'Second', id: 'b' }, status: { smtpRunning: true } },
    ],
  });
  await click('Email Sandbox');
  expect(call).toHaveBeenCalledTimes(1);
  expect(w.text()).not.toContain('First');
  expect(w.text()).toContain('Second');
  call.mockResolvedValueOnce({ accepted: true, message: 'Accepted' });
  await click('Send sample email');
  expect(call).toHaveBeenCalledWith('mailSendSample', { project: 'b', to: 'sample1@example.test' });
  expect(call).toHaveBeenCalledTimes(2);
  await click('Show original data');
  expect(w.findAll('tbody tr')).toHaveLength(2);
  expect(w.text()).toContain('original@example.test');
  expect(data).toEqual(table(parse(source).root, defaults));
  w.unmount();
});
it('offers no send action for a stopped mailbox', async () => {
  const { w, click } = render();
  call.mockResolvedValueOnce({ projects: [] });
  await click('Create sample data');
  await click('Email Sandbox');
  expect(w.text()).toContain('Start SMTP');
  expect(w.text()).not.toContain('Send sample email');
  expect(call).toHaveBeenCalledTimes(1);
  w.unmount();
});
