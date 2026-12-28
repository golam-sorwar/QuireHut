import { mount, flushPromises } from '@vue/test-utils';
import { reactive } from 'vue';
import { afterEach, expect, it, vi } from 'vitest';
import * as bridge from '@/lib/bridge';
import { blankProject, blankRequest } from '@/components/devtools/api/request';
import { mock, routeFromAnswer, routesFromRequests } from '@/components/devtools/api/mock';
import MockServer from '@/components/devtools/api/MockServer.vue';

afterEach(() => {
  vi.restoreAllMocks();
  mock.port = null;
  mock.warning = '';
  mock.activity = [];
});
it('creates only template paths from OpenAPI requests without sending anything', () => {
  const send = vi.spyOn(bridge, 'call');
  const request = { ...blankRequest(), address: '{{server}}/students/{{id}}?mode=demo' };
  const rs = routesFromRequests([
    request,
    request,
    { ...request, address: 'https://example.test/groups/{group}/orders/:id', method: 'POST' },
    { ...request, address: 'https://example.test/token/private-code' },
  ]);
  expect(rs.map((r) => [r.method, r.path])).toEqual([
    ['GET', '/students/:id'],
    ['POST', '/groups/{group}/orders/:id'],
  ]);
  expect(JSON.stringify(rs)).not.toContain('example.test');
  expect(JSON.stringify(rs)).not.toContain('mode');
  expect(send).not.toHaveBeenCalled();
});

it('copies a complete safe answer without any credentials, response headers, cookies or request parameters', () => {
  const r = { ...blankRequest(), address: 'https://example.test/orders/{{id}}?token=ignored' };
  const reply = { status: 202, body: '{"ok":true}', mime: 'application/json', headers: [['Set-Cookie', 'session=demo']] };
  const route = routeFromAnswer(r, reply);
  expect(route).toMatchObject({
    method: 'GET',
    path: '/orders/:id',
    body: reply.body,
    status: 202,
    headers: [{ kind: 'plain', name: 'Content-Type', value: 'application/json' }],
  });
  for (const value of ['token', 'ignored', 'session', 'example.test']) expect(JSON.stringify(route)).not.toContain(value);
  for (const bad of [{ binary: true }, { more: true }, { body: '{"token":"private"}' }, { status: 999 }])
    expect(routeFromAnswer(r, { ...reply, ...bad })).toBeNull();
});

it('can create OpenAPI routes, configure a condition and reorder duplicate templates before starting', async () => {
  const p = reactive(blankProject());
  p.requests[0]!.address = '{{server}}/orders/{{id}}';
  const send = vi.spyOn(bridge, 'call').mockResolvedValue({ port: 12345, activity: [] });
  const w = mount(MockServer, { props: { project: p } });
  await w.get('button[aria-label="Create routes from requests"]').trigger('click');
  expect(p.routes[0]?.path).toBe('/orders/:id');
  await w.get('button[aria-label="Duplicate route"]').trigger('click');
  await w.get('button[aria-label="Add condition"]').trigger('click');
  await w.get('[aria-label="Condition 1 source"]').setValue('header');
  await w.get('[aria-label="Condition 1 field"]').setValue('X-Test');
  await w.get('[aria-label="Condition 1 equals"]').setValue('review');
  await w.get('button[aria-label="Move route up"]').trigger('click');
  expect(p.routes[0]?.when).toEqual([{ source: 'header', field: 'X-Test', equals: 'review' }]);
  expect(send).not.toHaveBeenCalled();
  await w
    .findAll('button')
    .find((b) => b.text() === 'Start server')!
    .trigger('click');
  await flushPromises();
  expect(send).toHaveBeenCalledWith('apiStudio', { ask: expect.objectContaining({ act: 'start', routes: p.routes }) });
  w.unmount();
});
