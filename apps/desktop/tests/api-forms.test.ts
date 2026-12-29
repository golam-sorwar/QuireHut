import { mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { ApiField } from '@/bindings/ApiField';
import { answerTable } from '@/components/devtools/api/answerTable';
import type { Reply } from '@/components/devtools/api/checks';
import { params } from '@/components/devtools/api/credentials';
import { safeMessage } from '@/components/devtools/api/live';
import { mock } from '@/components/devtools/api/mock';
import MockServer from '@/components/devtools/api/MockServer.vue';
import { fieldSteps } from '@/components/devtools/api/path';
import { blankProject, blankRequest, prepare, projectProblem } from '@/components/devtools/api/request';
import { runRows, type RunResult } from '@/components/devtools/api/runner';
import { createSending } from '@/components/devtools/api/sending';
import { createSession, sessionKey } from '@/components/devtools/api/session';
import * as variables from '@/components/devtools/api/variables';
import * as bridge from '@/lib/bridge';

beforeEach(() => localStorage.clear());
afterEach(() => {
  mock.port = null;
  vi.restoreAllMocks();
});
const plain = (name: string, value: string): ApiField => ({ kind: 'plain', name, value });
const reply = (body: string): Reply => ({
  status: 200,
  bytes: body.length,
  elapsed: 1,
  headers: [],
  body,
  mime: 'application/json',
});

/** Each variable uses the next one three times. One by one that is more than fourteen million steps. */
function wide(end = 'x') {
  const project = blankProject();
  const names = [...'abcdefghijklmnop'];
  const list = () => names.map((n, i) => plain(n, i === names.length - 1 ? end : `{{${names[i + 1]}}}`.repeat(3)));
  project.environments = Array.from({ length: 5 }, (_, i) => ({ name: 'E' + i, variables: list() }));
  project.requests = Array.from({ length: 10 }, () => ({ ...blankRequest(), address: 'http://127.0.0.1/{{a}}' }));
  return project;
}
const quick = (run: () => void) => {
  const begun = performance.now();
  run();
  expect(performance.now() - begun).toBeLessThan(1500);
};

it('edits a small project whose variables stand for a very long text, and does not take it as checked', () => {
  const project = wide();
  // It cannot be read completely, so it is refused, and at once.
  quick(() => expect(projectProblem(project)).toMatch(/^Use fewer or shorter variables.+ Look at request 1\.$/));
  const session = createSession();
  session.project.value = project;
  quick(() => {
    for (let i = 0; i < 20; i++) {
      session.request.value.address += 'x';
      expect(session.ready.value.problems).toEqual(['Use a smaller request.']);
    }
  });
  // A password is still found behind the long ones, in the last environment too.
  project.environments[4]!.variables.push(plain('word', 'synthetic-only'));
  project.requests[9]!.address = 'http://127.0.0.1/{{a}}';
  project.requests[9]!.body = 'password={{word}}';
  quick(() => expect(projectProblem(project)).toContain('Look at request 10'));
});
it('decodes an identical run of query pairs once and checks a different last value', () => {
  const decoded = vi.spyOn(URLSearchParams.prototype, Symbol.iterator);
  const repeated = '?first=1' + '&item=Bearer'.repeat(100);
  expect(params(repeated + '&item=Bearer+last')).toBe(true);
  expect(decoded.mock.contexts[0]).toHaveProperty('size', 3);
  expect(params(repeated + '&item=Bearer')).toBe(false);
  expect(params(repeated + '&item=Bearer&%74oken=last')).toBe(true);
  expect(params('&'.repeat(4 << 20) + '&password=last')).toBe(true);
});
it('refuses a project that is too large to be checked, and does not save it as if it were', () => {
  const project = blankProject();
  // Each address is another one with signs that all count, so none of them stands for the others.
  const variables = Array.from({ length: 1499 }, (_, i) => plain('v' + i, i + '{{long}}'));
  variables.push(plain('long', 'a=b&'.repeat(15_000)), plain('word', 'synthetic-only'));
  project.environments = [{ name: 'Local', variables }];
  project.requests = Array.from({ length: 1500 }, (_, i) => ({ ...blankRequest(), address: `http://127.0.0.1/?x={{v${i}}}` }));
  project.requests[1499]!.address = 'http://127.0.0.1/?password={{word}}';
  quick(() => expect(projectProblem(project)).toMatch(/^Use fewer or shorter variables.+ Look at request \d+\.$/));
  // With less to read, the password at the end is found.
  project.requests.splice(0, 1490);
  expect(projectProblem(project)).toMatch(/^Move passwords.+ Look at request 10\.$/);
});
it('looks for a password in every request of a large project', () => {
  const project = blankProject();
  project.environments = Array.from({ length: 10 }, (_, i) => ({
    name: 'E' + i,
    variables: [plain('base', 'http://127.0.0.' + (i + 1)), plain('word', i === 9 ? 'synthetic-only' : '')],
  }));
  const body = '{"name":"some value","n":[1,2,3]}\n'.repeat(120);
  project.requests = Array.from({ length: 1000 }, () => ({ ...blankRequest(), address: '{{base}}/a', body }));
  expect(projectProblem(project)).toBe('');
  project.requests.at(-1)!.headers = [plain('X-Password', '{{word}}')];
  expect(projectProblem(project)).toContain('Look at request 1000');
});
it('works out the variables of an environment once while a request is typed', () => {
  const session = createSession();
  session.active.value.variables.push(plain('host', 'http://127.0.0.1'), plain('base', '{{host}}/v1'));
  const make = vi.spyOn(variables.asWritten, 'has');
  session.request.value.address = '{{base}}/a';
  expect(session.ready.value.request.address).toBe('http://127.0.0.1/v1/a');
  const asked = make.mock.calls.length;
  session.request.value.address = '{{base}}/ab';
  expect(session.ready.value.request.address).toBe('http://127.0.0.1/v1/ab');
  expect(make.mock.calls.length).toBe(asked);
  (session.active.value.variables[0] as { value: string }).value = 'http://127.0.0.2';
  expect(session.ready.value.request.address).toBe('http://127.0.0.2/v1/ab');
});

function shop() {
  const token: ApiField = { kind: 'secret', name: 'token' };
  const project = blankProject();
  project.environments[0]!.variables = [token, plain('user', 'lily')];
  const values = new Map([[token, 'pw-{{user}}-9']]);
  return { project, token, values, environment: project.environments[0]! };
}
it('hides a secret as it was entered and as it is sent, also from a request that does not use it', () => {
  const { project, values, environment } = shop();
  const { secrets } = prepare(blankRequest(), environment, values);
  expect(secrets.sort()).toEqual(['pw-lily-9', 'pw-{{user}}-9']);
  project.routes = [{ method: 'GET', path: '/a', status: 200, delay: 0, body: 'It is pw-lily-9.', table: null, headers: [] }];
  expect(projectProblem(project, values)).toContain('mock route 1');
  expect(safeMessage({ id: 1, kind: 'received', at: 0, text: 'It is pw-lily-9.' }, secrets).text).toContain('hidden');
  // A secret in a field of a request can be sent from every environment.
  const own: ApiField = { kind: 'secret', name: 'X-A' };
  const two = [environment, { name: 'Test', variables: [plain('user', 'rose')] }];
  expect(variables.secretForms(two, new Map([[own, 'v-{{user}}']])).sort()).toEqual(['v-lily', 'v-rose', 'v-{{user}}']);
});
it('neither keeps such an answer as a mock route nor serves it', async () => {
  const { project } = shop();
  const session = createSession();
  session.project.value = project;
  session.credentials.set(session.active.value.variables[0]!, 'pw-{{user}}-9');
  const sending = createSending(session, () => false);
  vi.spyOn(bridge, 'call').mockResolvedValue(reply('{"seen":"pw-lily-9"}') as never);
  session.request.value.address = 'http://127.0.0.1:9000/a';
  await sending.send();
  expect(sending.candidate.value).not.toBeNull();
  sending.makeRoute();
  expect(session.project.value.routes).toEqual([]);
  expect(session.failure.value).toBe('Remove secret values before creating a route.');

  session.project.value.routes.push(sending.candidate.value!);
  const w = mount(MockServer, {
    props: { project: session.project.value },
    global: { provide: { [sessionKey as symbol]: session } },
  });
  const start = w.findAll('button').find((b) => b.text().trim() === 'Start server')!;
  expect(start.attributes('disabled')).toBeDefined();
  w.unmount();
});
it('knows the form that a value kept from an answer gives a secret', () => {
  const session = createSession();
  session.active.value.variables.push({ kind: 'secret', name: 'token' });
  session.credentials.set(session.active.value.variables[0]!, 'pw-{{id}}-9');
  expect(session.known.value).toEqual(['pw-{{id}}-9']);
  session.captures.value.set(0, new Map([['id', '51']]));
  expect(session.known.value).toContain('pw-51-9');
});
it('offers no table with the form a secret has in its row', async () => {
  const { project, values } = shop();
  const table = answerTable();
  const rows: RunResult[] = await runRows(
    project,
    0,
    [0],
    [{ user: 'rose' }],
    values,
    1,
    async () => reply('{"seen":"pw-rose-9"}'),
    () => false,
    table.collect,
  );
  expect(rows).toHaveLength(1);
  expect(table.finish(rows)).toBeNull();
});
it('finds names between braces at once, whatever stands around them', () => {
  quick(() => expect(variables.pieces('{{' + ' '.repeat(50_000))).toHaveLength(1));
  expect(variables.pieces('a{{ b }}{{{c}}}{{}}{{ }}{{d')).toEqual(['a', 'b', '{', 'c', '}{{}}{{ }}{{d']);
});
it('does not take a path apart that is longer than any real one', () => {
  const long = 'a.'.repeat(3000);
  expect(fieldSteps(long)).toEqual([long]);
  expect(fieldSteps('a.'.repeat(2048))).toHaveLength(2049);
});
