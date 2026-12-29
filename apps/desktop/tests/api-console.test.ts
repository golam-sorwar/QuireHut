import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import ApiStudio from '@/components/devtools/api/ApiWorkspace.vue';
import { consoleLines, createConsole } from '@/components/devtools/api/console';
import { away, reach, displayTarget } from '@/components/devtools/api/dispatch';
import * as dispatch from '@/components/devtools/api/dispatch';
import FolderRun from '@/components/devtools/api/FolderRun.vue';
import { blankRequest } from '@/components/devtools/api/request';
import { createSending } from '@/components/devtools/api/sending';
import { createSession, sessionKey } from '@/components/devtools/api/session';
import * as bridge from '@/lib/bridge';
import { MASKED_SECRET } from '@/lib/devtools';

beforeEach(() => localStorage.clear());
afterEach(() => {
  dispatch.enabled.value = false;
  vi.restoreAllMocks();
});
const reply = { status: 200, body: '{}', headers: [] as [string, string][], elapsed: 12, bytes: 2 };
const plain = (name: string, value: string) => ({ kind: 'plain' as const, name, value });
const secret = (name: string) => ({ kind: 'secret' as const, name });
const text = (session: ReturnType<typeof createSession>) => JSON.stringify(session.log.lines.value);

it('never holds a secret of the address, the query, a header or the body', async () => {
  // A short one as well: three letters are too few to be found inside another text.
  for (const value of ['synthetic-harbour-81', 'q7z']) {
    const session = createSession();
    const sending = createSending(session, () => false);
    vi.spyOn(bridge, 'call').mockResolvedValue({ ...reply, body: JSON.stringify({ seen: value }) } as never);
    const variable = secret('personal');
    session.active.value.variables.push(variable);
    session.credentials.set(session.active.value.variables[0]!, value);
    Object.assign(session.request.value, {
      method: 'POST',
      address: 'http://127.0.0.1:9000/people/{{personal}}/orders?mine={{personal}}',
      query: [plain('who', '{{personal}}'), secret('key')],
      headers: [plain('X-Who', '{{personal}}')],
      body: '{"who":"{{personal}}"}',
      format: 'json',
    });
    session.credentials.set(session.request.value.query[1]!, value + '-own');
    await sending.send();
    expect(sending.problem.value).toBe('');
    expect(session.log.lines.value).toHaveLength(1);
    expect(session.log.lines.value[0]).toMatchObject({ method: 'POST', status: 200, elapsed: 12, bytes: 2, problem: '' });
    expect(session.log.lines.value[0]!.address).toContain('http://127.0.0.1:9000/people/');
    expect(text(session)).not.toContain(value);
    expect(text(session)).not.toContain(encodeURIComponent(value));
    vi.restoreAllMocks();
  }
});
it('covers what looks like a credential and a secret that an error repeats', () => {
  const log = createConsole();
  const line = log.add(
    { method: 'GET', address: 'http://127.0.0.1:9000/a?page=2', query: [plain('access_token', 'abcdef123456')] },
    ['synthetic-harbour-81'],
  );
  line.failed('The server refused synthetic-harbour-81.');
  const [entry] = log.lines.value;
  expect(entry!.address).toContain('http://127.0.0.1:9000/a?page=2');
  expect(entry!.address).not.toContain('abcdef123456');
  expect(entry!.problem).toContain('The server refused');
  expect(entry!.problem).not.toContain('harbour');
});
it('names the server of an address that is covered as a whole, but never a server that is a secret', () => {
  const log = createConsole();
  const shown = (address: string, secrets: string[] = []) => {
    log.add({ method: 'GET', address, query: [] }, secrets);
    return log.lines.value.at(-1)!.address;
  };
  expect(shown('http://127.0.0.1:9000/My%20files/a')).toBe('http://127.0.0.1:9000/' + MASKED_SECRET);
  expect(shown('http://lily:synthetic-pass@127.0.0.1:9000/a')).toBe('http://127.0.0.1:9000/' + MASKED_SECRET);
  expect(shown('http://synthetic-harbour-81.test/a%20b', ['synthetic-harbour-81'])).not.toContain('harbour');
  expect(shown('{{base}}/a')).toBe('{{base}}/a');
});
it('covers a value on the screen from the moment it is marked as secret', async () => {
  vi.spyOn(bridge, 'call').mockResolvedValue(reply as never);
  const w = mount(ApiStudio, { attachTo: document.body });
  const get = (name: string) => w.get('[aria-label="' + name + '"]');
  await get('Address').setValue('http://127.0.0.1:9000/quiet-harbour');
  await get('Send request').trigger('click');
  await flushPromises();
  await get('Console').trigger('click');
  const shown = () => w.get('section[aria-label="Console"]').text();
  expect(shown()).toContain('quiet-harbour');
  await get('Address').setValue('http://127.0.0.1:9000/');
  await get('Environments').trigger('click');
  await w
    .findAll('button')
    .find((b) => b.text() === 'Add variable')!
    .trigger('click');
  await get('Variable 1 name').setValue('password');
  await get('Variable 1 value').setValue('quiet-harbour');
  expect(shown()).not.toContain('quiet-harbour');
  w.unmount();
});
it('keeps the newest lines last and lets the oldest go', () => {
  const log = createConsole();
  for (let i = 0; i < consoleLines + 5; i++) log.add({ ...blankRequest(), address: 'http://127.0.0.1/' + i, query: [] }, []);
  expect(consoleLines).toBe(200);
  expect(log.lines.value).toHaveLength(consoleLines);
  expect(log.lines.value[0]!.address).toBe('http://127.0.0.1/5');
  expect(log.lines.value.at(-1)!.address).toBe('http://127.0.0.1/' + (consoleLines + 4));
});
it('says what went wrong: no answer, a failed check, or that a person cancelled', async () => {
  const session = createSession();
  const sending = createSending(session, () => false);
  const problems = () => session.log.lines.value.map((line) => line.problem);
  const send = vi.spyOn(dispatch, 'sendApi');
  send.mockRejectedValueOnce(new bridge.AppError({ code: 'invalidRequest', detail: 'Could not reach the server.' }));
  await sending.send();
  expect(problems().at(-1)).toBeTruthy();
  expect(session.log.lines.value.at(-1)!.status).toBeUndefined();

  session.project.value.checks = [
    [
      { kind: 'status', field: '', value: '201' },
      { kind: 'time', field: '', value: '500' },
    ],
  ];
  send.mockResolvedValueOnce(reply);
  await sending.send();
  expect(problems().at(-1)).toBe('1 of 2 checks failed');

  vi.spyOn(dispatch, 'cancelApi').mockResolvedValue(undefined);
  send.mockImplementationOnce(async () => {
    await sending.cancel();
    throw new Error();
  });
  await sending.send();
  expect(problems().at(-1)).toBe('Cancelled');
});
it('lists the requests of a folder run as well', async () => {
  const session = createSession();
  session.request.value.address = 'http://127.0.0.1:9000/run';
  vi.spyOn(dispatch, 'sendApi').mockResolvedValue({ ...reply, status: 500 });
  const w = mount(FolderRun, {
    props: { project: session.project.value, selected: 0, environment: 0, secrets: session.credentials },
    global: { provide: { [sessionKey as symbol]: session } },
  });
  for (const name of ['Review run', 'Run']) {
    await w
      .findAll('button')
      .find((b) => b.text().trim() === name)!
      .trigger('click');
    await flushPromises();
  }
  await vi.waitFor(() => expect(session.log.lines.value.at(-1)?.problem).toBe('Open the request and check its status.'));
  expect(session.log.lines.value).toMatchObject([{ address: 'http://127.0.0.1:9000/run', status: 500 }]);
  w.unmount();
});
it('opens from the last line, closes with Escape and writes nothing', async () => {
  const call = vi.spyOn(bridge, 'call').mockResolvedValue(reply as never);
  const w = mount(ApiStudio, { attachTo: document.body });
  const get = (name: string) => w.get('[aria-label="' + name + '"]');
  const button = () => w.get('.status-bar [aria-label="Console"]');
  await button().trigger('click');
  await flushPromises();
  expect(button().attributes('aria-expanded')).toBe('true');
  expect(document.activeElement).toBe(get('Sent requests').element);
  expect(get('Sent requests').text()).toContain('No requests yet');
  await get('Send request').trigger('click');
  await flushPromises();
  expect(get('Sent requests').text()).toMatch(/GET.*127\.0\.0\.1:8080.*200 OK.*12 ms/);
  await get('Clear console').trigger('click');
  expect(get('Sent requests').text()).toContain('No requests yet');
  await get('Sent requests').trigger('keydown', { key: 'Escape' });
  await flushPromises();
  expect(w.find('section[aria-label="Console"]').exists()).toBe(false);
  expect(document.activeElement).toBe(button().element);
  // What was sent is the only thing that left the page, and the layout holds no address.
  expect(call.mock.calls.map(([, args]: any) => args?.ask?.act).filter((act) => act && act !== 'send')).toEqual([]);
  expect(JSON.stringify({ ...localStorage })).not.toContain('127.0.0.1');
  w.unmount();
});
it('says where requests may go', () => {
  const near = displayTarget('http://localhost:3000'),
    far = displayTarget('http://api.example.test/a');
  expect(reach(near, false)).toBe('This computer only');
  expect(reach(displayTarget('{{base}}'), false)).toBe('This computer only');
  expect(reach(far, false)).toBe('This computer only · api.example.test is not allowed');
  expect(reach(near, true)).toBe('Sends to this computer · Other servers allowed');
  expect(reach(far, true)).toBe('Sends to api.example.test · Not encrypted');
  expect(reach(displayTarget('{{base}}'), true)).toBe('Other servers allowed');
  expect([near, far, displayTarget('')].map(away)).toEqual([false, true, false]);
});
