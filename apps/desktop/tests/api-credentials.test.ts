import { expect, it } from 'vitest';
import {
  blankProject,
  prepare,
  projectProblem,
  readyRequest,
  serializable,
  snippets,
  type Secrets,
} from '@/components/devtools/api/request';
import { conversationProblem, savedConversation } from '@/components/devtools/api/conversation';
import type { ApiField } from '@/bindings/ApiField';

const marker = 'synthetic-key-for-session';
function setup() {
  const p = blankProject(),
    request = p.requests[0]!,
    env = p.environments[0]!;
  p.folders = [['People', 'Customers', 'Current']];
  p.groups = [
    { path: ['People', 'Customers'], signIn: { slot: 'student', kind: 'bearer' } },
    { path: ['People'], signIn: { kind: 'key', slot: 'entry' } },
    { path: ['Other'], signIn: { kind: 'basic', slot: 'other' } },
  ];
  env.variables = [{ kind: 'secret', name: 'student' }];
  const values: Secrets = new Map([[env.variables[0]!, marker]]);
  const get = () => prepare(readyRequest(p, 0), env, values);
  return { p, request, env, values, get };
}
it('keeps ordinary filters in the query only and never exempts a sign-in callback', () => {
  const { p, request, get } = setup();
  request.address = 'http://localhost/orders?state=open&statusCode=201';
  request.query = [{ kind: 'plain', name: 'product_code', value: 'B-12' }];
  expect(get().blocked).toBe(false);
  expect(projectProblem(p)).toBe('');
  expect(serializable(p).requests[0]?.query).toEqual(request.query);
  request.headers = [{ kind: 'plain', name: 'state', value: 'open' }];
  expect(get().blocked).toBe(true);
  request.headers = [];
  for (const path of [
    'oauth/callback?state=open',
    'orders?state=open&code=1234',
    'orders?state=unrecognised-long-string',
    'orders?token=open',
  ]) {
    request.address = 'http://localhost/' + path;
    expect(get().blocked, path).toBe(true);
    expect(projectProblem(p), path).toBeTruthy();
  }
});
it('does not give a copied code sample a known secret pasted under an ordinary name', () => {
  const { request, get } = setup();
  request.query.push({ kind: 'plain', name: 'filter', value: marker });
  expect(JSON.stringify(snippets(get().preview))).not.toContain(marker);
});
it('inherits the nearest folder without mutating the request and permits an explicit opt out', () => {
  const { p, request, get } = setup();
  const ready = get();
  expect(ready.request.headers).toContainEqual({ kind: 'plain', name: 'Authorization', value: 'Bearer ' + marker });
  expect(ready.request.signIn?.slot).toBe('student');
  expect(ready.secrets).toContain('Bearer ' + marker);
  expect(ready.problems).toEqual([]);
  expect(JSON.stringify(snippets(ready.preview))).not.toContain(marker);
  expect(JSON.stringify(serializable(p))).not.toContain(marker);
  expect(request.signIn).toBeUndefined();
  expect(request.headers).toEqual([]);
  request.signIn = { kind: 'none', slot: '' };
  expect(get().request.headers).toEqual([]);
});
it('keeps API keys and Basic credentials out of copies, replaces one matching header, and hides serialized passwords', () => {
  const { p, request, get } = setup();
  request.signIn = { kind: 'key', slot: 'student', header: 'X-Campus-Key' };
  request.headers.push({ kind: 'plain', name: 'x-campus-key', value: 'old' });
  expect(get().request.headers).toEqual([{ kind: 'plain', name: 'X-Campus-Key', value: marker }]);
  expect(JSON.stringify(snippets(get().preview))).not.toContain(marker);
  request.headers = [];
  request.signIn = { kind: 'basic', slot: 'student', username: 'guest' };
  const encoded = btoa('guest:' + marker);
  expect(get().request.headers[0]?.value).toBe('Basic ' + encoded);
  expect(get().secrets).toContain(encoded);
  expect(JSON.stringify([snippets(get().preview), serializable(p)])).not.toContain(encoded);
});
it('never accepts a plain credential as a sign-in slot and names missing values before send', () => {
  const { p, get, env, values } = setup();
  values.clear();
  expect(get().missing).toContain('student');
  env.variables = [{ kind: 'plain', name: 'student', value: marker }];
  expect(get().problems.join(' ')).toMatch(/secret/i);
  expect(projectProblem(p)).toMatch(/secret/i);
  expect(JSON.stringify(get().preview)).not.toContain(marker);
});
it('expands form fields as data, and leaves multipart headers to the sender', () => {
  const { request, get } = setup();
  const field: ApiField = { kind: 'plain', name: 'label', value: 'a b&c' };
  Object.assign(request, { format: 'form', method: 'POST', fields: [field] });
  expect(get().preview.body).toBe('label=a+b%26c');
  expect(get().request.headers.some((h) => h.name === 'Content-Type')).toBe(true);
  Object.assign(request, { format: 'multipart', fields: [field] });
  expect(get().request.fields).toEqual([field]);
  expect(get().request.headers.some((h) => h.name === 'Content-Type')).toBe(false);
});
it('encodes GraphQL as JSON without retaining interpolated credentials', () => {
  const { p, request, env, get } = setup();
  env.variables.push({ kind: 'plain', name: 'id', value: '42' });
  Object.assign(request, {
    method: 'POST',
    format: 'graphql',
    body: 'query { person(id: {{id}}) { name } }',
    variables: '{"count":3}',
  });
  expect(JSON.parse(get().preview.body)).toEqual({ query: 'query { person(id: 42) { name } }', variables: { count: 3 } });
  expect(get().request.headers.find((h) => h.name === 'Content-Type')?.value).toBe('application/json');
  expect(serializable(p).requests[0]?.body).toContain('{{id}}');
});

it('never saves a sign-in token under an ordinary name, and still opens an older project that holds one', () => {
  const token = ['eyJhbGciOiJIUzI1NiJ9', 'eyJzdWIiOiIxIn0', 'c2lnbmF0dXJl'].join('.');
  const { p, request } = setup();
  const withHeader = (value: string) => {
    request.headers = [{ kind: 'plain', name: 'Sec-WebSocket-Protocol', value }];
    return p;
  };
  for (const value of [token, `bearer, ${token}`, `Bearer,${token}`, `graphql-ws, ${token}`, 'bearer, s3cr3tSyntheticOnly99']) {
    expect(projectProblem(withHeader(value)), value).toContain('Look at request 1.');
    expect(projectProblem(p, [], true), value).toBe('');
    const { conversation } = savedConversation(
      'Live',
      'ws',
      { address: 'ws://localhost/', headers: request.headers, query: '', variables: '' },
      [],
      [],
    );
    expect(conversationProblem(blankProject(), conversation, []), value).toContain('Remove secret values');
  }
  for (const value of [
    'bearer, graphql-transport-ws',
    'graphql-ws, v12.stomp',
    'bearer, {{token}}',
    'eyJpZCI6MTIzNDU2fQ==',
    '1.24.3',
    '2026-01-05T10:30:00.000Z',
    '3f2504e0-4f89-41d3-9a0c-0305e82c3301',
    'https://example.com/a.b.c?page=2',
  ])
    expect(projectProblem(withHeader(value)), value).toBe('');
});
