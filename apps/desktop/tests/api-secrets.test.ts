import { afterEach, expect, it, vi } from 'vitest';
import cases from '../../../tests/fixtures/secret-spellings.json';
import type { ApiField } from '@/bindings/ApiField';
import { answerText } from '@/components/devtools/api/answerText';
import { readReply, type Reply } from '@/components/devtools/api/checks';
import { blankProject, blankRequest, prepare, projectProblem } from '@/components/devtools/api/request';
import { createSession } from '@/components/devtools/api/session';
import { coverSecrets, holdsSecret } from '@/components/devtools/api/spelling';

afterEach(() => vi.restoreAllMocks());
const plain = (name: string, value: string): ApiField => ({ kind: 'plain', name, value });
const secret = (name: string): ApiField => ({ kind: 'secret', name });
const many = <T>(length: number, make: (i: number) => T) => Array.from({ length }, (_, i) => make(i));
type Change = Partial<ReturnType<typeof blankRequest>>;
function large(environments: number, variables: (i: number) => ApiField[], requests: number, change: (i: number) => Change) {
  const project = blankProject();
  project.environments = many(environments, (i) => ({ name: 'E' + i, variables: variables(i) }));
  project.requests = many(requests, (i) => ({ ...blankRequest(), method: 'POST', ...change(i) }));
  return project;
}
/** The machine that runs the tests can be busy, so the best of three counts. */
function quick<T>(run: () => T, most = 1500) {
  let best = Infinity,
    result: T;
  for (let i = 0; i < 3 && best >= most; i++) {
    const begun = performance.now();
    result = run();
    best = Math.min(best, performance.now() - begun);
  }
  expect(best).toBeLessThan(most);
  return result!;
}
const unread = /^Use fewer or shorter variables.+ Look at request \d+\.$/;
const reply = (body: string, mime = 'application/json'): Reply => ({
  status: 200,
  bytes: body.length,
  elapsed: 1,
  headers: [],
  body,
  mime,
});
const mask = '•••••••• (masked)';
const note = (body: string, secrets: string[] = []) =>
  answerText(reply(body), readReply(reply(body)), secrets)
    .replace(/^`+\w*\n|\n`+$/g, '')
    .replaceAll(mask, '#');

it('finds a secret in every usual spelling, as the programs do', () => {
  expect(cases.length).toBeGreaterThan(20);
  for (const { secrets, text, covered } of cases) {
    expect(coverSecrets(text, secrets, '*'), text).toBe(covered);
    expect(holdsSecret(text, secrets), text).toBe(text !== covered);
  }
});

it('opens large ordinary projects at once, and still finds a password in their last environment', () => {
  const picture = 'iVBORw0KGgoAAAANSUhEUgAA';
  const rows = (length: number) => many(length, (i) => ({ id: i, name: 'Person ' + i, note: 'some words' }));
  const body = (length: number) => JSON.stringify({ first: '{{id}}', rows: rows(length) });
  const base = (i: number) => plain('base', 'http://127.0.0.1:' + (4000 + i));
  for (const differs of [false, true])
    for (const [size, requests, environments] of [
      [20, 200, 15],
      [20, 200, 20],
      [5, 500, 30],
      [2, 1000, 40],
    ] as const) {
      const value = (i: number) => plain('picture', (differs ? 'E' + i : '') + picture.repeat(size * 43));
      const make = (i: number) => ({ address: '{{base}}/' + i, body: '{"n":' + i + ',"picture":"{{picture}}"}' });
      const project = large(environments, (i) => [base(i), value(i)], requests, make);
      expect(quick(() => projectProblem(project))).toBe('');
      project.environments.at(-1)!.variables.push(plain('word', 'hunter2'));
      project.requests.at(-1)!.body = '{"picture":"{{picture}}","password":"{{word}}"}';
      expect(projectProblem(project)).toContain('Look at request ' + requests);
    }
  for (const [length, requests, environments] of [
    [1000, 60, 30],
    [130, 500, 20],
    [60000, 1, 20],
  ] as const) {
    const make = (i: number) => ({ address: '{{base}}/' + i, body: body(length) });
    const project = large(environments, (i) => [base(i), plain('id', String(i))], requests, make);
    expect(quick(() => projectProblem(project), 4000)).toBe('');
    project.requests.at(-1)!.body = body(length).slice(0, -1) + ',"in":{"token":["{{id}}"]}}';
    expect(projectProblem(project)).toContain('Look at request ' + requests);
  }
});
it('answers in about a second for a small file that asks for too much, and never takes it as checked', () => {
  const lists = '[' + '[1],'.repeat(16000) + '1]';
  // One text, however often it is sent.
  expect(
    quick(() =>
      projectProblem(
        large(
          1,
          () => [plain('w', lists)],
          1000,
          () => ({ body: '{{w}}' }),
        ),
      ),
    ),
  ).toBe('');
  const everywhere = (value: string, change: (i: number) => Change) =>
    quick(() => projectProblem(large(20, (i) => [plain('v', i + value)], 500, change)), 3500);
  expect(everywhere('&a=1'.repeat(15000), (i) => ({ address: 'http://127.0.0.1/{{v}}/x' + i + '?a' + i + '={{v}}' }))).toMatch(
    unread,
  );
  expect(everywhere('word "x '.repeat(7500), (i) => ({ body: '{"a' + i + '{{v}}":1}' }))).toMatch(unread);
  const names = '[' + many(150000, (i) => '"{{v}}' + i + '"').join() + ']';
  expect(
    quick(
      () =>
        projectProblem(
          large(
            50,
            (i) => [plain('v', String(i))],
            1,
            () => ({ body: names }),
          ),
        ),
      3500,
    ),
  ).toMatch(unread);
}, 20_000);
it('does not take a variable as checked that is too long to be read', () => {
  const holds = (length: number) =>
    large(
      1,
      () => [plain('all', '{"pad":"' + 'x'.repeat(length) + '","password":"{{word}}"}'), plain('word', 'hunter2')],
      1,
      () => ({
        body: '{{all}}',
      }),
    );
  for (const length of [60_000, 70_000, 900_000]) expect(projectProblem(holds(length))).toMatch(/^Move passwords.+request 1\.$/);
  const doubled = many(16, (i) => plain('v' + i, i < 15 ? `{{v${i + 1}}}`.repeat(3) : 'x'));
  expect(
    quick(() =>
      projectProblem(
        large(
          1,
          () => doubled,
          1,
          () => ({ body: '{{v0}}' }),
        ),
      ),
    ),
  ).toMatch(unread);
});

it('takes a secret for none that a plain variable shows already', () => {
  const token = secret('X-Token');
  const project = blankProject();
  project.environments = [
    { name: 'Shop', variables: [plain('client', 'shop-01'), plain('num', '1'), plain('at', 'in {{client}}')] },
  ];
  project.requests = [
    { ...blankRequest(), address: 'http://127.0.0.1:4984/me', headers: [token] },
    { ...blankRequest(), address: 'http://127.0.0.1:4984/1' },
  ];
  for (const text of ['{{client}}', '{{num}}', '{{at}}', ' {{client}} ']) {
    const values = new Map([[token, text]]);
    expect(projectProblem(project, values), text).toBe('');
    expect(prepare(project.requests[1]!, project.environments[0]!, values).secrets, text).toEqual([]);
    expect(prepare(project.requests[0]!, project.environments[0]!, values).request.headers[0]!.value, text).toContain('1');
  }
  // One that holds more than that stays a secret, and one that was typed again as it is does too.
  const more = new Map([[token, 'k-{{client}}']]);
  expect(prepare(project.requests[1]!, project.environments[0]!, more).secrets).toEqual(['k-{{client}}', 'k-shop-01']);
  expect(projectProblem(project, new Map([[token, 'shop-01']]))).toContain('environment 1');
  // A plain variable that names a secret shows nothing.
  const key = secret('key');
  project.environments[0]!.variables = [key, plain('sign', '{{key}}')];
  const through = new Map([
    [key, 'pw-lily-9'],
    [token, '{{sign}}'],
  ]);
  expect(prepare(project.requests[1]!, project.environments[0]!, through).secrets).toEqual(['pw-lily-9']);
});
it('knows a secret in the letters of a basic sign-in, and inside the text of a body', () => {
  const session = createSession();
  const key = secret('key');
  session.active.value.variables.push(key);
  session.credentials.set(session.active.value.variables[0]!, 'pw"9/x');
  session.project.value.requests.push({ ...blankRequest(), signIn: { kind: 'basic', slot: 'key', username: 'lily' } });
  expect(session.known.value).toContain(btoa('lily:pw"9/x'));
  // Also for a request that signs in another way.
  expect(session.ready.value.secrets).toContain(btoa('lily:pw"9/x'));
  for (const body of ['{"a":"pw\\"9/x"}', '{"a":"pw\\u00229\\/x"}', 'a=pw%229%2fx', btoa('lily:pw"9/x')]) {
    session.project.value.requests[0]!.body = body;
    expect(projectProblem(session.project.value, session.known.value), body).toContain('request 1');
  }
});

it('takes apart no value without names, so that requests are prepared as quickly as before', () => {
  const environment = {
    name: 'L',
    variables: [plain('base', 'http://127.0.0.1'), ...many(100, (i) => plain('v' + i, 'value ' + i))],
  };
  const request = { ...blankRequest(), address: '{{base}}/{{v1}}' };
  const looked = vi.spyOn(String.prototype, 'matchAll');
  expect(prepare(request, environment, new Map()).request.address).toBe('http://127.0.0.1/value 1');
  expect(looked.mock.calls.length).toBeLessThan(20);
});
