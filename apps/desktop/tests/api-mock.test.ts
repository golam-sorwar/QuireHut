import { mount, flushPromises } from '@vue/test-utils';
import { reactive } from 'vue';
import { afterEach, expect, it, vi } from 'vitest';
import * as bridge from '@/lib/bridge';
import { blankProject, blankRequest } from '@/components/devtools/api/request';
import { mock, refresh, routeFromAnswer, routesFromRequests } from '@/components/devtools/api/mock';
import { unsafeRoute } from '@/components/devtools/api/request';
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

it('explains the running server’s decisions without inferring matches from status or keeping request data', async () => {
  const matched = { method: 'POST', route: '/orders/:id', status: 404 };
  const missed = { method: 'Other', route: 'No matching route', status: 404 };
  const firstMiss = { route: 1, condition: 2, source: 'header', field: 'private', value: 'private' };
  const call = vi.spyOn(bridge, 'call').mockResolvedValue({
    port: 12345,
    activity: [
      { ...matched, decision: { matched: 1, conditions: 2, body: 'private' } },
      { ...matched, decision: { matched: 2, conditions: 1, firstMiss } },
      { ...matched, decision: { matched: 3, conditions: 0, firstMiss } },
      { ...missed, decision: { reason: 'condition', firstMiss: { ...firstMiss, source: 'body' } } },
      { ...missed, decision: { reason: 'method' } },
      { ...missed, decision: { reason: 'path' } },
      { ...missed, decision: { reason: 'condition', firstMiss: { ...firstMiss, source: 'private' } } },
    ],
  });
  const w = mount(MockServer, { props: { project: blankProject() } });
  await refresh();
  const rows = w.findAll('.activity li').map((row) => row.text());
  expect(rows[0]).toContain('Route 1 matched the method, path and all 2 conditions.');
  expect(rows[1]).toContain('Route 2 matched the method, path and its condition.');
  expect(rows[1]).toContain('Route 1: condition 2 (header) did not match.');
  expect(rows[2]).toContain('Route 3 matched the method and path. No conditions.');
  expect(rows[3]).toContain('Route 1: condition 2 (body) did not match.');
  expect(rows[4]).toContain('The path matched, but the method did not.');
  expect(rows[5]).toContain('No route matched the path.');
  expect(JSON.stringify(mock.activity)).not.toContain('private');
  expect(w.text()).not.toContain('private');
  expect(call).toHaveBeenCalledExactlyOnceWith('apiStudio', { ask: { act: 'status' } });
  w.unmount();
});

it('scripts a sequence of answers for a route, copies it on duplicate and starts the server with it', async () => {
  const p = reactive(blankProject());
  p.requests[0]!.address = '{{server}}/orders/{{id}}';
  const send = vi.spyOn(bridge, 'call').mockResolvedValue({ port: 12345, activity: [] });
  const w = mount(MockServer, { props: { project: p } });
  await w.get('button[aria-label="Create routes from requests"]').trigger('click');
  await w
    .findAll('button')
    .find((b) => b.text().trim() === 'Turn the response into a sequence')!
    .trigger('click');
  expect(p.routes[0]?.sequence).toEqual([{ status: p.routes[0]!.status, body: p.routes[0]!.body }]);
  await w.get('button[aria-label="Add sequence step"]').trigger('click');
  await w.get('[aria-label="Sequence step 2 status"]').setValue(409);
  await w.get('[aria-label="Sequence step 2 response"]').setValue('{"taken":true}');
  await w.get('button[aria-label="Duplicate route"]').trigger('click');
  expect(p.routes[1]?.sequence).toEqual(p.routes[0]?.sequence);
  expect(p.routes[1]?.sequence).not.toBe(p.routes[0]?.sequence);
  // Two identical unconditional routes would be refused, so the copy gets its own path.
  p.routes[1]!.path = '/orders/:id/items';
  await w
    .findAll('button')
    .find((b) => b.text() === 'Start server')!
    .trigger('click');
  await flushPromises();
  expect(w.text()).toContain('Reset scenario');
  expect(send).toHaveBeenLastCalledWith('apiStudio', { ask: expect.objectContaining({ act: 'start', routes: p.routes }) });
  expect(JSON.stringify(send.mock.lastCall)).toContain('409');
  w.unmount();
});

it('says which answer of a sequence the server chose', async () => {
  vi.spyOn(bridge, 'call').mockResolvedValue({
    port: 12345,
    activity: [{ method: 'GET', route: '/orders/:id', status: 409, decision: { matched: 1, conditions: 0, step: 2 } }],
  });
  const w = mount(MockServer, { props: { project: blankProject() } });
  await refresh();
  expect(w.findAll('.activity li')[0]!.text()).toContain("Answer 2 of the route's sequence.");
  w.unmount();
});

it('refuses a mock route whose sequence response carries a pasted secret', () => {
  const route = routeFromAnswer(
    { ...blankRequest(), address: 'https://example.test/orders' },
    { status: 200, body: '{"ok":true}', mime: 'application/json' },
  )!;
  expect(route.sequence).toBeUndefined();
  expect(unsafeRoute(route)).toBe(false);
  route.sequence = [{ status: 201, body: 'Bearer synthetic-token' }];
  expect(unsafeRoute(route)).toBe(true);
});
