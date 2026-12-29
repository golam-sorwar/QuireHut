import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { ref } from 'vue';
import names from '../../../tests/fixtures/answer-names.json';
import cases from '../../../tests/fixtures/secret-spellings.json';
import type { ApiField } from '@/bindings/ApiField';
import { answerText } from '@/components/devtools/api/answerText';
import { readReply, type Reply } from '@/components/devtools/api/checks';
import { coverDoc, hides } from '@/components/devtools/api/cover';
import { assigned, params } from '@/components/devtools/api/credentials';
import { projectFile } from '@/components/devtools/api/project';
import { blankProject, blankRequest, prepare, projectProblem } from '@/components/devtools/api/request';
import SendRequest from '@/components/devtools/api/SendRequest.vue';
import { createSending } from '@/components/devtools/api/sending';
import { createSession } from '@/components/devtools/api/session';
import { coverSecrets, holdsSecret } from '@/components/devtools/api/spelling';
import * as variables from '@/components/devtools/api/variables';
import SendTo from '@/components/work/SendTo.vue';
import * as bridge from '@/lib/bridge';
import * as devtools from '@/lib/devtools';
import { readJson } from '@/lib/exact_json';
import * as store from '@/lib/store';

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
it('checks a repeated parameter name once per run and still inspects every value', () => {
  const keys = vi.spyOn(devtools, 'isSecretEnvKey');
  const repeated = 'item=1&'.repeat(100);
  for (const check of [assigned, params]) {
    keys.mockClear();
    expect(check(repeated + 'token={{key}}&token=last')).toBe(true);
    expect(keys.mock.calls.length).toBe(2);
    expect(check(repeated + 'token={{key}}&item=last')).toBe(false);
  }
  expect(params(repeated + 'item=Bearer+last')).toBe(true);
});
it('locates the names in a JSON body once and distinguishes quoted and bare values', () => {
  const found = vi.spyOn(variables, 'places');
  const body = String.raw`{"label":"say \"{{v}}\"","items":[{{v}},"{{v}}"],"password":{{field}}}`;
  const project = large(
    1,
    () => [plain('v', '1'), plain('field', 'null')],
    1,
    () => ({ body }),
  );
  expect(projectProblem(project)).toBe('');
  expect(found.mock.calls.filter(([text]) => text === body)).toHaveLength(1);
  project.environments[0]!.variables[1] = plain('field', '42');
  expect(projectProblem(project)).toContain('Look at request 1');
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

it('covers a column for its name only if that is no everyday word, as the programs do', () => {
  for (const name of names.covered) expect(hides(name, 'B-12'), name).toBe(true);
  for (const name of names.plain) expect(hides(name, 'B-12'), name).toBe(false);
  const table = (body: string) => JSON.stringify(coverDoc(readJson(body), [])).replaceAll(mask, '#');
  expect(table('{"code":"B-12","state":{"open":true,"count":1}}')).toBe(
    JSON.stringify(readJson('{"code":"B-12","state":{"open":true,"count":1}}')),
  );
  expect(table('{"code":"SplxlOBeZQQYbYS6WxSbIA"}')).toContain('"value":"#"');
  // A note is stricter.
  expect(note('{"code":"B-12"}')).toBe('{\n  "code": "#"\n}');
});
it('covers columns, whole keys and every spelling in the text for a note', () => {
  expect(note('name,password,n\r\nlily,hunter2,007\r\n"a, b","two\nlines, ""x""",8')).toBe(
    'name,password,n\nlily,#,007\n"a, b","#",8',
  );
  expect(note('name;api key\nlily;x1\nanna;')).toBe('name;api key\nlily;#\nanna;');
  expect(note('a\tsecret\n1\t2')).toBe('a\tsecret\n1\t#');
  expect(note('id,name\n1,lily')).toBe('id,name\n1,lily');
  const lines = 'MIIEvQIBADANBgkqhkiG9w0BAQEFAASC\nq83vEjRWeJA=\n';
  for (const kind of ['PRIVATE KEY', 'RSA PRIVATE KEY', 'OPENSSH PRIVATE KEY', 'PGP PRIVATE KEY BLOCK'])
    expect(note(`key:\n-----BEGIN ${kind}-----\n${lines}-----END ${kind}-----\nend`), kind).toBe('key:\n#\nend');
  expect(note('key:\n-----BEGIN PRIVATE KEY-----\n' + lines)).toBe('key:\n#');
  expect(note('a\r\nline-one\r\nline-two\r\nb', ['line-one\nline-two'])).toBe('a\n#\nb');
  expect(note('?q=a%26b%2Fc or a&amp;b/c', ['a&b/c'])).toBe('?q=# or #');
  expect(note('abc,x\nxabcx,1\n5,abc', ['abc'])).toBe('#,x\nxabcx,1\n5,#');
  expect(note('{"v":"abc","w":"xabcx","n":1987651,"m":12,"t":true,"z":null}', ['abc', '98765', '12'])).toBe(
    '{\n  "v": "#",\n  "w": "xabcx",\n  "n": "#",\n  "m": "#",\n  "t": true,\n  "z": null\n}',
  );
});
it('covers the same in a table and a spreadsheet, and says so', async () => {
  const sent = vi.spyOn(store, 'openReviewedTable').mockImplementation(() => {});
  const said = vi.spyOn(store, 'notify').mockImplementation(() => {});
  const body =
    '[{"name":"lily","password":"hunter2","code":"at ab\\/cdEFgh99","n":987651,"in":{"token":"x1"},"link":"/a"},{"name":"anna","password":null}]';
  const show = (response: Reply, more = {}) =>
    mount(SendRequest, {
      props: { response, environment: 'local', previous: null, busy: false, problem: '', curl: '', checks: [], ...more },
      global: { stubs: { SendTo: true } },
    });
  const w = show(reply(body), { secrets: ['ab/cdEFgh99', '98765'] });
  await w.get('[aria-label="Open as table"]').trigger('click');
  const rows = [
    ['lily', mask, 'at ' + mask, mask, '{"token":"' + mask + '"}', '/a'],
    ['anna', 'null', '', '', '', ''],
  ];
  expect(sent.mock.calls[0]![0].rows.map((row) => row.cells)).toEqual(rows);
  expect(said).toHaveBeenLastCalledWith('Secret values are covered', expect.any(String));
  const sendTo = w.getComponent(SendTo);
  expect((await sendTo.props('records')!()).rows.map((row) => row.cells)).toEqual(rows);
  expect(said).toHaveBeenCalledTimes(2);
  expect(sendTo.props('text')!()).toContain('"code": "' + mask);
  expect(said).toHaveBeenCalledTimes(3);
  w.unmount();
  // Nothing is said about an answer without any.
  const plainly = show(reply('[{"name":"lily"}]'), { secrets: ['ab/cdEFgh99'] });
  await plainly.get('[aria-label="Open as table"]').trigger('click');
  expect(sent.mock.calls[1]![0].rows[0]!.cells).toEqual(['lily']);
  expect(said).toHaveBeenCalledTimes(3);
  plainly.unmount();
});
it('gives the secrets along when a long answer is made into a sheet', async () => {
  const call = vi.spyOn(bridge, 'call').mockResolvedValue({ handle: 'sheet' } as never);
  const session = createSession();
  session.active.value.variables.push(secret('token'));
  session.credentials.set(session.active.value.variables[0]!, 'ab/cdEFgh99');
  const sending = createSending(session, () => false);
  sending.response.value = { ...reply('name,password\nlily,hunter2', 'text/csv'), id: 'answer' };
  await sending.sheetAnswer();
  expect(call).toHaveBeenCalledWith('apiStudio', { ask: { act: 'sheet', id: 'answer', secrets: ['ab/cdEFgh99'] } });
});

it('says once when the work cannot be kept for recovery', async () => {
  vi.useFakeTimers();
  try {
    const call = vi.spyOn(bridge, 'call').mockResolvedValue(null as never);
    const drafts = () =>
      call.mock.calls.filter(([, args]) => (args as any).ask.act === 'draft' && (args as any).ask.project).length;
    const said = vi.spyOn(store, 'notify').mockImplementation(() => {});
    const project = ref(blankProject()),
      file = ref('first'),
      status = ref('');
    const write = async (address: string) => {
      project.value.requests[0]!.address = address;
      file.value = JSON.stringify(project.value);
      await vi.advanceTimersByTimeAsync(300);
    };
    const w = mount({
      setup() {
        const known = ref<string[]>([]);
        const kept = projectFile(project, file, ref('first'), new Map(), known, ref(false), ref(''), status, true);
        void kept.start();
        return () => null;
      },
    });
    await flushPromises();
    await write('http://127.0.0.1/a');
    expect([drafts(), status.value]).toEqual([1, '']);
    await write('http://127.0.0.1/?token=abc');
    expect(drafts()).toBe(1);
    expect(status.value).toMatch(/can’t be recovered yet.+Move passwords.+Look at request 1/);
    status.value = '';
    await write('http://127.0.0.1/?token=abcd');
    expect(status.value).toBe('');
    await write('http://127.0.0.1/b');
    expect(drafts()).toBe(2);
    // It is said again after it was kept, and another message stays.
    status.value = 'Request removed.';
    await write('http://127.0.0.1/?token=abc');
    expect(status.value).toBe('Request removed.');
    expect(said).toHaveBeenCalledTimes(1);
    w.unmount();
  } finally {
    vi.useRealTimers();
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
