import { afterEach, expect, it, vi } from 'vitest';
import { mount, flushPromises } from '@vue/test-utils';
import { reactive } from 'vue';
import * as bridge from '@/lib/bridge';
import * as devtools from '@/lib/devtools';
import { blankProject } from '@/components/devtools/api/request';
import Live from '@/components/devtools/api/Live.vue';
import * as transport from '@/components/devtools/api/live';
import { safeMessage, replay, type LiveMessage } from '@/components/devtools/api/live';

const line = (id: number, text = 'sample ' + id): LiveMessage => ({ id, at: 1700000000000 + id, kind: 'received', text });
const input = { ...line(1, '{"number":42}'), method: 'POST', path: '/hooks/visits' };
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
    props: { environment: project.environments[0]!, environmentId: 'local', credentials },
    attachTo: document.body,
  });
  const field = (name: string) => w.get('[aria-label="' + name + '"]');
  const press = async (name: string) => {
    const button = w.findAll('button').find((b) => b.text().trim() === name || b.attributes('aria-label') === name);
    expect(button, name).toBeDefined();
    await button!.trigger('click');
    await flushPromises();
  };
  return { w, invoke, field, press };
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
