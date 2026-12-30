import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import type { Reply } from '@/components/devtools/api/checks';
import * as response from '@/components/devtools/api/response';
import SendRequest from '@/components/devtools/api/SendRequest.vue';
import SendTo from '@/components/work/SendTo.vue';
import * as bridge from '@/lib/bridge';
import { readJson } from '@/lib/exact_json';
import * as store from '@/lib/store';

vi.mock('@/components/devtools/api/response', async (original) => {
  const real = await original<typeof response>();
  return { ...real, asTable: vi.fn(real.asTable) };
});
afterEach(() => vi.restoreAllMocks());

function show(body: string, cut = body.length) {
  const more = cut < body.length;
  if (more) vi.spyOn(bridge, 'call').mockResolvedValue({ body: body.slice(cut), next: body.length, more: false });
  const reply: Reply = {
    status: 200,
    bytes: body.length,
    elapsed: 4,
    headers: [],
    mime: 'application/json',
    id: 'a',
    more,
    next: cut,
    body: body.slice(0, cut),
  };
  const openSheet = vi.fn().mockResolvedValue({ handle: 'sheet' });
  const w = mount(SendRequest, {
    props: { response: reply, environment: 'local', previous: null, busy: false, problem: '', curl: '', checks: [], openSheet },
  });
  return { w, openSheet };
}

it('sends a complete root array beyond the page cell limit to the worker without building the table', async () => {
  const rows = Array.from({ length: 2001 }, (_, i) => ({ [`v${i % 500}`]: i }));
  const { w, openSheet } = show(JSON.stringify(rows));
  expect(w.find('[aria-label="Open as table"]').exists()).toBe(false);
  const send = w.getComponent(SendTo);
  expect(send.props('records')).toBeUndefined();
  expect(send.props('openSheet')).toBeDefined();
  expect(openSheet).not.toHaveBeenCalled();
  expect(await send.props('openSheet')!()).toEqual({ handle: 'sheet' });
  expect(openSheet).toHaveBeenCalledOnce();
  expect(response.asTable).not.toHaveBeenCalled();
  w.unmount();
});

it.each([false, true])('rejects repeated names on both spreadsheet routes (in parts: %s)', async (more) => {
  const body = '[{"v":1,"v":2}]';
  const { w } = show(body, more ? 1 : body.length);
  if (more) expect(w.findComponent(SendTo).exists()).toBe(false);
  await vi.waitFor(() => expect(w.find('[aria-label="Open in JSON Studio"]').exists()).toBe(true));
  const send = w.getComponent(SendTo);
  expect(send.props('records')).toBeUndefined();
  expect(send.props('openSheet')).toBeUndefined();
  w.unmount();
});

it('stops an oversized covered copy before asking to replace the JSON input or switching studios', async () => {
  const notify = vi.spyOn(store, 'notify').mockImplementation(() => {});
  const body = JSON.stringify(Array(49000).fill({ password: 'x' }));
  expect(body.length).toBe(833001);
  const { w } = show(body);
  await w.get('[aria-label="Open in JSON Studio"]').trigger('click');
  expect(w.emitted('json')?.length ?? 0).toBe(0);
  expect(notify).toHaveBeenCalledWith(expect.stringContaining('JSON Studio'), expect.stringContaining('2 MiB'), 'error');
  w.unmount();
});

it('builds the table of an answer only when it is looked at', async () => {
  const body = JSON.stringify(Array.from({ length: 5000 }, (_, id) => ({ id, name: 'Person ' + id, note: 'x'.repeat(20) })));
  const { w } = show(body, 100);
  await vi.waitFor(() => expect(w.findAll('.leaf')).toHaveLength(200));
  await flushPromises();
  expect(w.getComponent(SendTo).props('openSheet')).toBeDefined();
  const table = w.findAll('[aria-label="Response sections"] button').find((b) => b.text().trim() === 'Table');
  expect(table).toBeDefined();
  expect(response.asTable).not.toHaveBeenCalled();
  await table!.trigger('click');
  expect(w.text()).toContain('Showing 100 of 5000 rows.');
  expect(response.asTable).toHaveBeenCalledTimes(1);
  w.unmount();
});
it('knows without a table which answers have one', () => {
  const read = (text: string) => response.tableColumns(readJson(text));
  expect(read('[{"a":1},{"b":2}]')).toEqual(['a', 'b']);
  for (const text of ['[]', '[{}]', '[1]', '[{"a":1},2]', '{"a":1}', '[{"a":1,"a":2}]']) expect(read(text), text).toBeNull();
});
