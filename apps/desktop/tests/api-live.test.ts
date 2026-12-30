import { afterEach, expect, it, vi } from 'vitest';
import { mount, flushPromises, type VueWrapper } from '@vue/test-utils';
import { reactive } from 'vue';
import * as bridge from '@/lib/bridge';
import * as devtools from '@/lib/devtools';
import { blankProject } from '@/components/devtools/api/request';
import ApiWorkspace from '@/components/devtools/api/ApiWorkspace.vue';
import * as dispatch from '@/components/devtools/api/dispatch';
import Live from '@/components/devtools/api/Live.vue';
import * as transport from '@/components/devtools/api/live';
import { safeMessage, replay, type LiveMessage } from '@/components/devtools/api/live';
import { messageLines, reviewMessages } from '@/components/devtools/api/liveReview';

const line = (id: number, text = 'sample ' + id): LiveMessage => ({ id, at: 1700000000000 + id, kind: 'received', text });
const input = { ...line(1, '{"number":42}'), method: 'POST', path: '/hooks/visits' };
const hiddenLine = JSON.stringify({ id: 1, kind: 'received', at: input.at, text: transport.hiddenMessage }) + '\n';
const inboxToken = 'synthetic-inbox-value';
afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
});
function setup() {
  const project = blankProject(),
    credentials = reactive(new Map());
  vi.spyOn(bridge, 'native', 'get').mockReturnValue(true);
  const invoke = vi.spyOn(transport, 'live').mockImplementation(async (ask) => {
    if (ask.act === 'inbox') return { connected: true, port: 4528, inboxToken, messages: [input] };
    if (ask.act === 'read') return { connected: true, messages: [line(10001, 'fresh')] };
    if (ask.act === 'send') return { connected: true, messages: [{ ...line(10002, ask.text), kind: 'sent' }] };
    if (ask.act === 'stop') return { connected: false, messages: [] };
    return { connected: true, messages: Array.from({ length: 10000 }, (_, i) => line(i + 1)) };
  });
  const w = mount(Live, {
    props: { environment: project.environments[0]!, environmentId: 'local', credentials, known: [] },
    attachTo: document.body,
  });
  return { w, invoke, ...controls(w) };
}
function controls(w: VueWrapper) {
  const field = (name: string) => w.get('[aria-label="' + name + '"]');
  const press = async (name: string) => {
    const button = w.findAll('button').find((b) => b.text().trim() === name || b.attributes('aria-label') === name);
    expect(button, name).toBeDefined();
    await button!.trigger('click');
    await flushPromises();
  };
  return { field, press };
}
it('never connects on mount, typing or tab changes and keeps 10,000 rows smooth with only a visible window', async () => {
  const { w, press, invoke, field } = setup();
  try {
    await field('Live address').setValue('ws://127.0.0.1:8809/events');
    expect(invoke).not.toHaveBeenCalled();
    await press('Connect');
    expect(invoke).toHaveBeenCalledWith(
      expect.objectContaining({
        act: 'connect',
        protocol: 'ws',
        url: 'ws://127.0.0.1:8809/events',
        environment: 'local',
        protected: false,
      }),
    );
    expect(w.text()).toContain('10,000');
    expect(w.findAll('[data-message]').length).toBeLessThan(80);
    await field('Filter messages').setValue('sample 9112');
    expect(w.findAll('[data-message]').length).toBe(1);
    await field('Filter messages').setValue('');
    await field('Message text').setValue('outgoing test');
    await press('Send message');
    expect(invoke).toHaveBeenCalledWith(expect.objectContaining({ act: 'send', text: 'outgoing test' }));
    await press('Disconnect');
    expect(invoke).toHaveBeenCalledWith(expect.objectContaining({ act: 'stop' }));
  } finally {
    w.unmount();
  }
});
it('sets the webhook reply, inspects a delivery and prepares a local request for a separate Send action', async () => {
  const { w, press, invoke, field } = setup();
  try {
    await press('Webhook inbox');
    await field('Inbox status').setValue(202);
    await field('Inbox answer').setValue('Received');
    expect(invoke).not.toHaveBeenCalled();
    await press('Start inbox');
    expect(invoke).toHaveBeenCalledWith(expect.objectContaining({ act: 'inbox', port: 0, status: 202, body: 'Received' }));
    expect(w.text()).toContain('http://127.0.0.1:4528');
    await w.get('[data-message]').trigger('click');
    await press('Send again');
    expect(w.emitted('replay')?.[0]?.[0]).toMatchObject({
      method: 'POST',
      body: input.text,
      address: 'http://127.0.0.1:8080/hooks/visits',
      headers: [],
    });
    expect(invoke.mock.calls.map(([ask]) => ask.act)).not.toContain('send');
  } finally {
    w.unmount();
  }
  expect(invoke).toHaveBeenCalledWith(expect.objectContaining({ act: 'stop' }));
});
it.each([
  ['CSV', 'name,passwd\na,lavender'],
  ['CSV with a separator line', 'sep=,\r\nname,passwd\r\na,lavender'],
  ['multipart form', '--boundary\r\nContent-Disposition: form-data; name="passwd"\r\n\r\nlavender\r\n--boundary--'],
])('omits a private %s delivery from the view, replay, checks and both kinds of message file', async (_, text) => {
  const { w, press, invoke, field } = setup();
  const delivery = { ...input, text };
  const ordinary = { ...input, id: 2, text: text.replace('passwd', 'colour').replace('lavender', 'blue') };
  invoke.mockResolvedValueOnce({ connected: true, port: 4528, inboxToken, messages: [delivery, ordinary] });
  const call = vi.spyOn(bridge, 'call').mockResolvedValue({ grant: 'out' });
  try {
    await press('Webhook inbox');
    await press('Start inbox');
    await w.get('[data-message="1"]').trigger('click');
    expect(w.text()).not.toContain('lavender');
    expect(w.text()).not.toContain('Send again');
    expect(replay(delivery)).toBeNull();
    expect(replay(ordinary)?.body).toBe(ordinary.text);
    await field('Filter messages').setValue('hidden');
    await press('Save messages');
    await field('Select message 1').setValue(true);
    await press('Run check');
    expect(field('Conversation report').text()).toContain('Skipped: private');
    await press('Save selected messages with text');
    const files = call.mock.calls.filter(([name]) => name === 'runTool');
    expect(files).toHaveLength(2);
    for (const [, args] of files) expect(args).toMatchObject({ params: { content: hiddenLine } });
    await press('Stop inbox');
    await press('WebSocket');
    invoke.mockResolvedValueOnce({ connected: true, messages: [] });
    await press('Connect');
    await field('Message text').setValue(text);
    await press('Send message');
    expect(w.get('[role="alert"]').text()).toContain('Remove credentials');
    expect(invoke.mock.calls.map(([ask]) => ask.act)).not.toContain('send');
  } finally {
    w.unmount();
  }
});
it('protects a Basic sign-in from the open project even in an ordinary webhook field', async () => {
  const encoded = btoa('user:warm');
  const delivery = { ...input, text: JSON.stringify({ id: encoded }) };
  vi.spyOn(bridge, 'native', 'get').mockReturnValue(true);
  vi.spyOn(dispatch, 'configure').mockResolvedValue(undefined);
  vi.spyOn(transport, 'live').mockResolvedValue({ connected: true, port: 4528, inboxToken, messages: [delivery] });
  const call = vi.spyOn(bridge, 'call').mockResolvedValue({ grant: 'out' });
  const w = mount(ApiWorkspace, { attachTo: document.body });
  const { press, field } = controls(w);
  try {
    await press('Sign-in');
    await field('Sign-in method').setValue('basic');
    await field('Username').setValue('user');
    await field('Secret variable').setValue('login');
    await field('Sign-in secret').setValue('warm');
    await press('Apply sign-in');
    await press('Live');
    await press('Webhook inbox');
    await press('Start inbox');
    await w.get('[data-message]').trigger('click');
    expect(w.text()).not.toContain(encoded);
    expect(w.text()).not.toContain('Send again');
    expect(replay(delivery, [encoded])).toBeNull();
    await field('Select message 1').setValue(true);
    await press('Save selected messages with text');
    const file = call.mock.calls.find(([name]) => name === 'runTool')?.[1];
    expect(file).toMatchObject({ params: { content: hiddenLine } });
    await field('Message check').setValue('contains');
    await field('Expected text').setValue(encoded);
    await press('Run check');
    expect(w.text()).toContain('non-secret');
  } finally {
    w.unmount();
  }
});
it('copies the inbox token only on request and keeps it out of messages, files and replays', async () => {
  vi.useFakeTimers();
  const { w, press, invoke } = setup();
  const copy = vi.spyOn(devtools, 'copyToClipboard').mockResolvedValue({ ok: true });
  const call = vi.spyOn(bridge, 'call').mockResolvedValueOnce({ grant: 'out' }).mockResolvedValueOnce(null);
  invoke.mockResolvedValueOnce({ connected: true, port: 4528, inboxToken, messages: [] }).mockResolvedValueOnce({
    connected: true,
    port: 4528,
    latest: 1,
    messages: [{ ...line(1, '[private message]'), kind: 'webhook' }],
  });
  try {
    await press('Webhook inbox');
    await press('Start inbox');
    await vi.advanceTimersByTimeAsync(400);
    await flushPromises();
    expect(w.text()).toContain('X-QuireHut-Token');
    expect(w.text()).toContain('Message hidden for privacy.');
    expect(w.html()).not.toContain(inboxToken);
    expect(copy).not.toHaveBeenCalled();
    await press('Copy address');
    expect(copy).toHaveBeenLastCalledWith('http://127.0.0.1:4528', true);
    await press('Copy token');
    expect(copy).toHaveBeenLastCalledWith(inboxToken, true);
    await w.get('[data-message]').trigger('click');
    expect(w.text()).not.toContain('Send again');
    await press('Stop inbox');
    expect(w.text()).not.toContain('Copy token');
    await press('Save messages');
    expect(call).toHaveBeenCalledWith('runTool', expect.anything());
    const saved = call.mock.calls.find(([name]) => name === 'runTool')?.[1] as any;
    expect(JSON.parse(saved.params.content)).toMatchObject({ text: 'Message hidden for privacy.' });
    expect(JSON.parse(saved.params.content)).not.toHaveProperty('method');
    expect(JSON.parse(saved.params.content)).not.toHaveProperty('path');
    expect(JSON.stringify(call.mock.calls)).not.toContain(inboxToken);
    expect(JSON.stringify(invoke.mock.calls)).not.toContain(inboxToken);
  } finally {
    w.unmount();
  }
});
it('sends event stream headers only on Connect and stops polling after Stop', async () => {
  vi.useFakeTimers();
  const { w, press, invoke, field } = setup();
  try {
    await press('Event stream');
    await field('Live address').setValue('http://localhost:8809/events');
    expect(invoke).not.toHaveBeenCalled();
    await press('Connect');
    await vi.advanceTimersByTimeAsync(1200);
    expect(invoke).toHaveBeenCalledWith(expect.objectContaining({ act: 'read', after: 10000 }));
    expect(w.find('[aria-label="Message text"]').exists()).toBe(false);
    await press('Disconnect');
    const count = invoke.mock.calls.length;
    await vi.advanceTimersByTimeAsync(2000);
    expect(invoke).toHaveBeenCalledTimes(count);
  } finally {
    w.unmount();
  }
});
it('reads every queued page of a closed stream before releasing it', async () => {
  vi.useFakeTimers();
  const { w, press, invoke } = setup();
  invoke
    .mockResolvedValueOnce({ connected: false, messages: Array.from({ length: 256 }, (_, i) => line(i + 1)), latest: 257 })
    .mockResolvedValueOnce({ connected: false, messages: [line(257)], latest: 257 });
  try {
    await press('Event stream');
    await press('Connect');
    await vi.advanceTimersByTimeAsync(80);
    expect(w.text()).toContain('257 messages');
    expect(invoke.mock.calls.map(([ask]) => ask.act)).toEqual(['connect', 'read', 'stop']);
    expect(invoke).toHaveBeenCalledWith(expect.objectContaining({ act: 'read', after: 256 }));
  } finally {
    w.unmount();
  }
});
it('discards credentials and refuses unsafe or ambiguous paths before display, replay or export', () => {
  for (const bad of [
    { ...input, text: 'Authorization: Bearer synthetic-only' },
    { ...input, text: '{"password":"synthetic-only"}' },
    { ...input, path: '/hooks?token=synthetic-only' },
  ]) {
    expect(JSON.stringify(safeMessage(bad, []))).not.toContain('synthetic-only');
    expect(replay(bad)).toBeNull();
  }
  expect(JSON.stringify(safeMessage(line(1, 'secret-marker'), ['secret-marker']))).not.toContain('secret-marker');
  for (const path of ['//example.com/test', '/\\outside', 'https://outside.test', '/hooks\r\nX: yes'])
    expect(replay({ ...input, path })).toBeNull();
});
it('does not turn webhook content into environment substitutions on replay', () => {
  expect(replay({ ...input, path: '/hooks/{{name}}' })).toBeNull();
  expect(replay({ ...input, text: '[private message]' })).toBeNull();
  expect(replay({ ...input, text: '[binary message]' })).toBeNull();
  expect(replay({ ...input, text: '*' })).toBeNull();
  expect(replay({ ...input, text: devtools.MASKED_SECRET })).toBeNull();
  const hidden = safeMessage({ ...input, text: '[private message]' }, []);
  expect(hidden.text).toBe('Message hidden for privacy.');
  expect(hidden).not.toHaveProperty('method');
  expect(hidden).not.toHaveProperty('path');
  expect(replay(hidden)).toBeNull();
  expect(replay({ ...input, text: '{"payload":"{{key}}"}' })).toBeNull();
  expect(replay({ ...input, text: '{"safe":{}}' })?.format).toBe('json');
});
it('uses a save grant for just the filtered messages and never serializes the operation', async () => {
  const { w, press, field } = setup();
  const call = vi.spyOn(bridge, 'call').mockResolvedValueOnce({ grant: 'out' }).mockResolvedValueOnce(null);
  try {
    await press('Connect');
    await field('Filter messages').setValue('sample 2134');
    await press('Save messages');
    const data = call.mock.calls.find(([name]) => name === 'runTool')?.[1] as any;
    expect(data.saveGrant).toBe('out');
    expect(data.params.content.trim().split('\n')).toHaveLength(1);
    expect(JSON.parse(data.params.content)).toMatchObject({ text: 'sample 2134' });
    expect(data.params.content).not.toContain('operation');
  } finally {
    w.unmount();
  }
});
it('checks only marked messages in conversation order and saves only the reviewed facts on request', async () => {
  const { w, press, invoke, field } = setup();
  const call = vi.spyOn(bridge, 'call').mockResolvedValueOnce({ grant: 'out' }).mockResolvedValueOnce(null);
  invoke.mockResolvedValueOnce({
    connected: true,
    messages: [
      { ...line(1, '{"orders":[{"item":"violet"}]}'), kind: 'sent' },
      line(2, 'unselected'),
      line(3, '{"orders":[{"item":"orange"}]}'),
      { ...line(4, '42 binary bytes'), kind: 'binary' },
      line(5, '{"password":"synthetic-only"}'),
    ],
  });
  try {
    await press('Connect');
    await w.get('[data-message="2"]').trigger('click');
    expect(w.text()).not.toContain('Run check');
    for (const id of [5, 4, 3, 1]) await field('Select message ' + id).setValue(true);
    await field('Filter messages').setValue('violet');
    expect(w.text()).toContain('3 outside the filter');
    await field('Message check').setValue('equals');
    await field('Message field').setValue('orders.0.item');
    await field('Expected text').setValue('violet');
    await press('Run check');
    const preview = field('Conversation report').element.textContent!;
    expect(preview).toContain('1 passed · 1 failed · 2 skipped');
    expect(preview).toMatch(/Message 1 · Sent.*Passed[\s\S]*Message 3 · Received.*Failed/);
    expect(preview).toContain('Skipped: binary');
    expect(preview).toContain('Skipped: private');
    expect(preview).not.toMatch(/Message 2 |unselected|orders|violet|orange|synthetic-only|127\.0\.0\.1/);
    expect(invoke.mock.calls.map(([ask]) => ask.act)).toEqual(['connect']);
    expect(call).not.toHaveBeenCalled();
    await press('Save report');
    expect(call).toHaveBeenCalledWith('pickSave', { name: 'Conversation.md' });
    expect(call).toHaveBeenCalledWith('runTool', {
      kind: 'devtools.save',
      handles: [],
      saveGrant: 'out',
      params: { tool: 'text', content: preview },
    });
    await field('Expected text').setValue('orange');
    expect(w.find('[aria-label="Conversation report"]').exists()).toBe(false);
    await press('Clear selection');
    expect(w.text()).not.toContain('Run check');
  } finally {
    w.unmount();
  }
});
it('keeps inbox credentials and unrelated messages out of selected exports and rejects private checks', async () => {
  const { w, press, invoke, field } = setup();
  const call = vi.spyOn(bridge, 'call').mockResolvedValueOnce({ grant: 'out' }).mockResolvedValueOnce(null);
  invoke.mockResolvedValueOnce({
    connected: true,
    port: 4528,
    inboxToken,
    messages: [input, { ...input, ...line(2, 'echo synthetic%2Dinbox%2Dvalue') }, line(3, 'other delivery')],
  });
  try {
    await press('Webhook inbox');
    await press('Start inbox');
    await field('Select message 2').setValue(true);
    await field('Select message 1').setValue(true);
    await field('Message check').setValue('contains');
    await field('Expected text').setValue(inboxToken);
    await press('Run check');
    expect(w.get('[role="alert"]').text()).toContain('non-secret');
    expect(w.text()).not.toContain('Save report');
    expect(call).not.toHaveBeenCalled();
    await field('Expected text').setValue('number');
    await press('Run check');
    const report = field('Conversation report').text();
    expect(report).toContain('1 passed · 0 failed · 1 skipped');
    expect(report).not.toMatch(/hooks|visits|number|inbox%2Dvalue/);
    await press('Stop inbox');
    await field('Filter messages').setValue('other delivery');
    await press('Save selected messages with text');
    const data = call.mock.calls.find(([name]) => name === 'runTool')?.[1] as any;
    expect(
      data.params.content
        .trim()
        .split('\n')
        .map((line: string) => JSON.parse(line)),
    ).toEqual([input, line(2, 'Message hidden for privacy.')]);
    expect(JSON.stringify(call.mock.calls)).not.toContain(inboxToken);
    expect(invoke.mock.calls.map(([ask]) => ask.act)).toEqual(['inbox', 'stop']);
  } finally {
    w.unmount();
  }
});
it('covers messages newly recognised as private and revokes their previous selection', async () => {
  const { w, press, invoke, field } = setup();
  const call = vi.spyOn(bridge, 'call').mockResolvedValueOnce({ grant: 'out' }).mockResolvedValueOnce(null);
  invoke.mockResolvedValueOnce({ connected: false, messages: [line(1, 'echo lavender')] });
  try {
    await press('Connect');
    await field('Select message 1').setValue(true);
    await press('Run check');
    await w.setProps({ credentials: new Map([[{ kind: 'secret', name: 'example' }, 'lavender']]) });
    expect(w.text()).not.toContain('lavender');
    expect(w.text()).not.toContain('Save report');
    await press('Save messages');
    expect(JSON.stringify(call.mock.calls)).toContain('Message hidden for privacy.');
    expect(JSON.stringify(call.mock.calls)).not.toContain('lavender');
  } finally {
    w.unmount();
  }
});
it.each(['Save messages', 'Save selected messages with text', 'Save report'])(
  'revokes pending %s and replay when the project recognises a new secret',
  async (action) => {
    const { w, press, invoke, field } = setup();
    const encoded = btoa('user:warm');
    const delivery = { ...input, text: JSON.stringify({ id: encoded }) };
    invoke.mockResolvedValueOnce({ connected: true, port: 4528, inboxToken, messages: [delivery] });
    let approve!: () => void;
    const call = vi.spyOn(bridge, 'call').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          approve = () => resolve({ grant: 'out' });
        }),
    );
    try {
      await press('Webhook inbox');
      await press('Start inbox');
      await press('Stop inbox');
      await w.get('[data-message]').trigger('click');
      expect(w.text()).toContain('Send again');
      if (action !== 'Save messages') {
        await field('Select message 1').setValue(true);
        await press('Run check');
        expect(field('Conversation report').text()).toContain('1 passed');
      }
      await press(action);
      // The grant and the new project value arrive in the same turn.
      approve();
      await w.setProps({ known: [encoded] });
      await flushPromises();
      expect(call.mock.calls.map(([name]) => name)).toEqual(['pickSave']);
      expect(w.text()).not.toContain('Save report');
      expect(w.text()).not.toContain('Send again');
      expect(field('Message').text()).toBe(transport.hiddenMessage);
      await w.setProps({ known: [] });
      expect(w.text()).not.toContain(encoded);
    } finally {
      w.unmount();
    }
  },
);
it('does not extend a selection on receipt or publish a stale report after its messages expire', async () => {
  vi.useFakeTimers();
  const { w, press, invoke, field } = setup();
  let approve!: () => void;
  const call = vi.spyOn(bridge, 'call').mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        approve = () => resolve({ grant: 'out' });
      }),
  );
  invoke
    .mockResolvedValueOnce({ connected: true, messages: [input] })
    .mockResolvedValueOnce({ connected: true, messages: [line(2, '{"another":1}')] })
    .mockResolvedValueOnce({ connected: true, messages: Array.from({ length: 9999 }, (_, i) => line(i + 3)) });
  try {
    await press('Event stream');
    await press('Connect');
    await field('Select message 1').setValue(true);
    await press('Run check');
    const first = field('Conversation report').text();
    expect(first).toContain('Event stream');
    await vi.advanceTimersByTimeAsync(400);
    expect(field('Conversation report').text()).toBe(first);
    expect((field('Select message 2').element as HTMLInputElement).checked).toBe(false);
    await press('Save report');
    await vi.advanceTimersByTimeAsync(400);
    expect(w.text()).toContain('expired');
    expect(w.text()).not.toContain('Save report');
    approve();
    await flushPromises();
    expect(call.mock.calls.map(([name]) => name)).toEqual(['pickSave']);
  } finally {
    w.unmount();
  }
});
it('checks exact JSON without accepting malformed or ambiguous fields or printing server text', () => {
  const rows = [line(1, '{"n":9007199254740993}'), line(2, '{"n":0,"n":9007199254740993}'), line(3, '{"n":"broken')];
  const report = reviewMessages(rows, 'ws', 'equals', 'n', '9007199254740993', []).report;
  expect(report).toContain('1 passed · 2 failed · 0 skipped');
  expect(report).toContain('repeated field');
  expect(report).not.toMatch(/9007199254740993|broken/);
  expect(reviewMessages([line(1, '{"a.b":null}')], 'ws', 'exists', '["a.b"]', '', []).report).toContain('1 passed');
  expect(reviewMessages(rows, 'ws', 'exists', 'user.password', '', []).report).toBeUndefined();
  expect(reviewMessages(rows, 'ws', 'contains', '', 'Bearer synthetic-only', []).report).toBeUndefined();
  expect(safeMessage({ ...input, path: '/hooks/visits' }, ['hooks/visits']).text).toContain('hidden');
});
it('never checks binary descriptions as payloads or adds transport details to the message file', () => {
  const binary = safeMessage({ ...line(1, '42 binary bytes'), kind: 'binary' }, []);
  const item = { ...binary, operation: 'not-a-message', headers: ['not-a-header'] };
  expect(reviewMessages([item], 'ws', 'contains', '', 'binary', []).report).toContain('0 passed · 0 failed · 1 skipped');
  expect(JSON.parse(messageLines([item])!)).toEqual(line(1, '42 binary bytes'));
  const unexpected = safeMessage({ ...input, kind: 'binary' }, []);
  expect(unexpected.text).toBe('[binary message]');
  expect(replay(unexpected)).toBeNull();
});
it('bounds checks by count and UTF-8 size and accounts for escaping in the JSONL file', () => {
  const rows = Array.from({ length: 100 }, (_, i) => line(i + 1, 'true'));
  expect(reviewMessages(rows, 'ws', 'json', '', '', []).report).toContain('100 passed');
  expect(reviewMessages([...rows, line(101)], 'ws', 'json', '', '', []).problem).toContain('100');
  expect(reviewMessages([], 'ws', 'json', '', '', []).report).toBeUndefined();
  const big = 'é'.repeat(512 * 1024);
  expect(reviewMessages([line(1, big), line(2, big), line(3, 'a')], 'ws', 'contains', '', 'a', []).problem).toContain('2 MiB');
  const escaped = '\u0000'.repeat(1024 * 1024);
  expect(messageLines([line(1, escaped), line(2, escaped)])).toBeUndefined();
});
