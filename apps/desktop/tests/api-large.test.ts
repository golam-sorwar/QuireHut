import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import type { Reply } from '@/components/devtools/api/checks';
import * as response from '@/components/devtools/api/response';
import SendRequest from '@/components/devtools/api/SendRequest.vue';
import * as bridge from '@/lib/bridge';
import { readJson } from '@/lib/exact_json';

vi.mock('@/components/devtools/api/response', async (original) => {
  const real = await original<typeof response>();
  return { ...real, asTable: vi.fn(real.asTable) };
});
afterEach(() => vi.restoreAllMocks());

it('builds the table of an answer only when it is looked at', async () => {
  const body = JSON.stringify(Array.from({ length: 5000 }, (_, id) => ({ id, name: 'Person ' + id, note: 'x'.repeat(20) })));
  vi.spyOn(bridge, 'call').mockResolvedValue({ body: body.slice(100), next: body.length, more: false } as never);
  const reply: Reply = {
    status: 200,
    bytes: body.length,
    elapsed: 4,
    headers: [],
    mime: 'application/json',
    id: 'a',
    more: true,
    next: 100,
    body: body.slice(0, 100),
  };
  const w = mount(SendRequest, {
    props: { response: reply, environment: 'local', previous: null, busy: false, problem: '', curl: '', checks: [] },
  });
  await vi.waitFor(() => expect(w.findAll('.leaf')).toHaveLength(200));
  await flushPromises();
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
