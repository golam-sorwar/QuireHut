import { mount } from '@vue/test-utils';
import * as core from '@tauri-apps/api/core';
import { afterEach, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import * as bridge from '@/lib/bridge';
import RequestEditor from '@/components/devtools/api/RequestEditor.vue';
import { sendApi } from '@/components/devtools/api/dispatch';
import { blankProject, serializable } from '@/components/devtools/api/request';
import { runRows } from '@/components/devtools/api/runner';
import { createSending } from '@/components/devtools/api/sending';
import { createSession, sessionKey } from '@/components/devtools/api/session';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
const reply = { status: 200, body: '{}', headers: [], elapsed: 2, bytes: 2 };
afterEach(() => {
  vi.restoreAllMocks();
});

function setup() {
  const session = createSession();
  const sending = createSending(session, () => false);
  session.section('Headers');
  const editor = mount(RequestEditor, {
    props: { blocked: false, cancelled: false, destination: '', clean: true, format: '' },
    global: { provide: { [sessionKey as symbol]: session } },
  });
  const checkbox = () => editor.get<HTMLInputElement>('input[type="checkbox"]:not(:disabled)');
  return { session, editor, sending, checkbox };
}

it('omits session cookies for only the chosen request on sends and each run row without editing the project', async () => {
  const call = vi.spyOn(bridge, 'call').mockResolvedValue(reply as never);
  const { session, editor, sending, checkbox } = setup();
  try {
    expect(editor.text()).toContain('Omit session cookies');
    expect(checkbox().element.checked).toBe(false);
    await checkbox().setValue(true);
    expect(call).not.toHaveBeenCalled();
    expect(session.dirty.value).toBe(false);
    expect(serializable(session.project.value)).toEqual(serializable(blankProject()));
    await sending.send();
    expect(call).toHaveBeenCalledWith('apiStudio', { ask: expect.objectContaining({ act: 'send', omitSessionCookies: true }) });
    const scope = session.environmentId.value;
    session.addRequest();
    session.section('Headers');
    await nextTick();
    expect(checkbox().element.checked).toBe(false);
    session.move(-1);
    session.project.value.groups = [{ path: [], signIn: { kind: 'none', slot: '' } }];
    call.mockClear();
    await runRows(
      session.project.value,
      0,
      [0, 1],
      [{}, {}],
      session.credentials,
      1,
      (request, secrets) => sendApi(request, secrets, crypto.randomUUID(), scope, { run: true }),
      () => false,
    );
    expect(call).toHaveBeenCalledTimes(4);
    for (const [i, omitSessionCookies] of [false, true, false, true].entries()) {
      expect(call).toHaveBeenNthCalledWith(i + 1, 'apiStudio', {
        ask: expect.objectContaining({ act: 'send', omitSessionCookies, environment: scope }),
      });
    }
    session.choose(1);
    session.section('Headers');
    await nextTick();
    expect(checkbox().element.checked).toBe(true);
    await checkbox().setValue(false);
    await sending.send();
    expect(call).toHaveBeenLastCalledWith('apiStudio', {
      ask: expect.objectContaining({ act: 'send', omitSessionCookies: false, environment: scope }),
    });
  } finally {
    editor.unmount();
  }
});

it('reports a declined write and an interrupted 201 according to the transport, even without history', async () => {
  vi.spyOn(bridge, 'native', 'get').mockReturnValue(true);
  const failure = { code: 'invalidRequest', detail: 'synthetic-private' };
  vi.mocked(core.invoke).mockResolvedValueOnce({ failure, outcome: 'notSent', status: null });
  vi.spyOn(bridge, 'call').mockResolvedValueOnce({ failure, outcome: 'incomplete', status: 201 } as never);
  const project = blankProject();
  const request = project.requests[0]!;
  request.method = 'POST';
  project.requests.push({ ...request, address: 'http://localhost:8080/' });
  request.address = 'https://localhost:8443/';
  const report = await runRows(
    project,
    0,
    [0, 1],
    [{}],
    new Map(),
    1,
    (input, secrets) => sendApi(input, secrets, crypto.randomUUID(), 'test', { run: true }),
    () => false,
  );
  expect(report).toMatchObject([
    { ok: false, outcome: 'notSent', status: 0 },
    { ok: false, outcome: 'incomplete', status: 201 },
  ]);
  expect(JSON.stringify(report)).not.toMatch(/synthetic-private|before repeating/);
});

it('passes the choice to the desktop gate separately from explicit request headers', async () => {
  vi.spyOn(bridge, 'native', 'get').mockReturnValue(true);
  const invoke = vi.mocked(core.invoke).mockResolvedValue(reply);
  const { session, editor, sending, checkbox } = setup();
  session.request.value.address = 'https://localhost:8443/';
  session.request.value.headers.push({ kind: 'secret', name: 'Cookie' });
  session.credentials.set(session.request.value.headers[0]!, 'custom=synthetic');
  try {
    await checkbox().setValue(true);
    await sending.send();
    expect(invoke).toHaveBeenCalledWith('api_send', {
      exchange: expect.objectContaining({
        omitSessionCookies: true,
        request: expect.objectContaining({ headers: [{ kind: 'plain', name: 'Cookie', value: 'custom=synthetic' }] }),
      }),
    });
    expect(session.file.value).not.toContain('synthetic');
  } finally {
    editor.unmount();
  }
});
