import { flushPromises, mount } from '@vue/test-utils';
import { nextTick, reactive } from 'vue';
import { afterEach, expect, it, vi } from 'vitest';
import * as bridge from '@/lib/bridge';
import type { ApiProject } from '@/bindings/ApiProject';
import { reviewConversation, savedConversation } from '@/components/devtools/api/conversation';
import Live from '@/components/devtools/api/Live.vue';
import * as transport from '@/components/devtools/api/live';
import type { LiveMessage, Snapshot } from '@/components/devtools/api/live';
import { blankProject, projectProblem, serializable } from '@/components/devtools/api/request';
import { createSession } from '@/components/devtools/api/session';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
});
const line = (id: number, text: string, kind = 'received'): LiveMessage => ({ id, at: 1700000000000 + id, kind, text });

/** A peer that answers each message with the next text. An answer stays away when there is none left. */
function setup(answers: string[] = [], project: ApiProject = reactive(blankProject()), closes = false) {
  vi.useFakeTimers();
  vi.spyOn(bridge, 'native', 'get').mockReturnValue(true);
  let id = 0,
    pending: LiveMessage[] = [];
  const left = [...answers];
  const asks: any[] = [];
  const spy = vi.spyOn(transport, 'live').mockImplementation(async (ask): Promise<Snapshot> => {
    asks.push(ask);
    if (ask.act === 'inbox') return { connected: true, port: 4528, inboxToken: 'synthetic-inbox', messages: [] };
    if (ask.act === 'send') {
      pending.push(line(++id, ask.text, 'sent'));
      const next = left.shift();
      if (next !== undefined) pending.push(line(++id, next));
      return { connected: true, messages: [] };
    }
    const messages = pending;
    pending = [];
    return { connected: !(closes && ask.act === 'read'), messages, latest: id };
  });
  const credentials = reactive(new Map());
  const w = mount(Live, {
    props: { project, environment: project.environments[0]!, environmentId: 'local', credentials, known: [] },
    attachTo: document.body,
  });
  const field = (name: string) => w.get('[aria-label="' + name + '"]');
  const press = async (name: string) => {
    const button = w.findAll('button').find((b) => b.text().trim() === name || b.attributes('aria-label') === name);
    expect(button, name).toBeDefined();
    await button!.trigger('click');
    await flushPromises();
  };
  const wait = async (ms = 900) => {
    await vi.advanceTimersByTimeAsync(ms);
    await flushPromises();
  };
  const say = async (text: string) => {
    await field('Message text').setValue(text);
    await press('Send message');
    await wait();
  };
  return { w, field, press, wait, say, asks, spy, project, credentials, answers: left };
}

it('keeps a conversation without secrets, opens it again and compares the new replies', async () => {
  const { w, field, press, wait, say, asks, project, credentials, answers } = setup([
    '{"id":1,"n":9007199254740993}',
    '{"password":"synthetic-only"}',
    'bye',
  ]);
  await field('Live address').setValue('ws://127.0.0.1:8809/chat');
  await press('Add live header');
  await field('Live header 1 name').setValue('Authorization');
  await field('Live header 1 value').setValue('Bearer synthetic-only');
  await press('Connect');
  await say('hello');
  await say('private');
  await say('end');
  await field('Conversation name').setValue('Greeting');
  await press('Keep conversation');
  expect(w.text()).toContain('1 private, binary or later message was left out');
  const [saved] = project.conversations!;
  expect(saved).toEqual({
    name: 'Greeting',
    kind: 'ws',
    address: 'ws://127.0.0.1:8809/chat',
    headers: [{ kind: 'secret', name: 'Authorization' }],
    messages: [
      { sent: true, text: 'hello' },
      { sent: false, text: '{"id":1,"n":9007199254740993}' },
      { sent: true, text: 'private' },
      { sent: true, text: 'end' },
      { sent: false, text: 'bye' },
    ],
    checks: [],
  });
  expect(JSON.stringify(serializable(project))).not.toContain('synthetic-only');
  expect(projectProblem(project)).toBe('');
  // A check becomes part of the conversation only after it was tried.
  await field('Select message 2').setValue(true);
  await field('Message check').setValue('equals');
  await field('Message field').setValue('id');
  await field('Expected text').setValue('1');
  await press('Run check');
  await press('Keep check');
  expect(project.conversations![0]!.checks).toEqual([{ kind: 'equals', field: 'id', value: '1' }]);
  await press('Disconnect');

  await field('Saved conversation').setValue('-1');
  await field('Live address').setValue('ws://127.0.0.1:1/');
  await field('Saved conversation').setValue('0');
  expect((field('Live address').element as HTMLInputElement).value).toBe('ws://127.0.0.1:8809/chat');
  await press('Connect and check');
  // The secret was never kept, so it is asked for again.
  expect(w.get('[role="alert"]').text()).toContain('Enter Authorization');
  await field('Live header 1 value').setValue('Bearer synthetic-only');
  answers.push('{ "n": 9007199254740993, "id": 1 }', '{"password":"synthetic-only"}', 'later');
  asks.length = 0;
  await press('Connect and check');
  await wait(3000);
  expect(asks.filter((ask) => ask.act === 'send').map((ask) => ask.text)).toEqual(['hello', 'private', 'end']);
  const result = field('Conversation result').text();
  expect(result).toContain('2 of 3 as expected');
  expect(result).toMatch(/Reply 1 · Same as saved.*Reply 2 · Different from saved.*Check 1.*Passed/);
  expect(result).not.toContain('later');
  await press('Remove conversation');
  expect(project.conversations).toEqual([]);
  w.unmount();
  expect(credentials.size).toBe(0);
});

it('says which reply did not arrive, waits only once and stops when the person leaves', async () => {
  const project = reactive(blankProject());
  const message = (sent: boolean, text: string) => ({ sent, text });
  project.conversations = [
    {
      name: 'Slow',
      kind: 'ws',
      address: 'ws://127.0.0.1:8809/',
      headers: [],
      messages: [message(true, 'a'), message(false, 'A'), message(true, 'b'), message(false, 'B'), message(false, 'C')],
      checks: [{ kind: 'unknown', field: '', value: '' }],
    },
  ];
  const { w, field, press, wait, asks, spy } = setup(['A'], project);
  await field('Saved conversation').setValue('0');
  // Stopped before there was a connection, so nothing can be said about the replies.
  let answer = () => {};
  spy.mockImplementationOnce(() => new Promise((resolve) => (answer = () => resolve({ connected: true, messages: [] }))));
  await press('Connect and check');
  await press('Disconnect');
  answer();
  await wait(6500);
  expect(w.find('[aria-label="Conversation result"]').exists()).toBe(false);
  await press('Connect and check');
  await wait(6500);
  const result = field('Conversation result').text();
  expect(result).toContain('1 of 4 as expected');
  expect(result).toMatch(/Reply 2 · Did not arrive.*Reply 3 · Did not arrive.*Unknown check · Failed/);
  await press('Disconnect');
  await press('Connect and check');
  await wait();
  await press('Clear messages');
  await wait(6500);
  expect(w.find('[aria-label="Conversation result"]').exists()).toBe(false);
  w.unmount();
  const count = asks.length;
  await wait(6500);
  expect(asks).toHaveLength(count);
});

it('refuses to keep a conversation that would put a secret into the project', async () => {
  const { w, field, press, say, project } = setup(['fine']);
  await press('Connect');
  await say('hello');
  await w.setProps({ known: ['lavender'] });
  await field('Conversation name').setValue('about lavender');
  await press('Keep conversation');
  expect(w.get('[role="alert"]').text()).toContain('Remove secret values');
  expect(project.conversations).toBeUndefined();
  w.unmount();
});

it('bounds what is kept and leaves binary, private and refused messages out', () => {
  const opening = { address: 'ws://127.0.0.1/', headers: [], query: '', variables: '' };
  const many = Array.from({ length: 130 }, (_, i) => line(i + 1, 'row ' + i));
  const kept = savedConversation('Many', 'ws', opening, many, []);
  expect([kept.conversation.messages.length, kept.left]).toEqual([100, 30]);
  const big = 'é'.repeat(100 * 1024);
  const long = savedConversation('Long', 'ws', opening, [line(1, big), line(2, big), line(3, 'after')], []);
  // What follows a gap would no longer be the same conversation.
  expect([long.conversation.messages.length, long.left]).toEqual([1, 2]);
  const odd = [line(1, '12 binary bytes', 'binary'), line(2, transport.hiddenMessage), line(3, 'token: x'), line(4, 'ok')];
  const { conversation } = savedConversation('Odd', 'ws', opening, odd, []);
  expect(conversation.messages).toEqual([{ sent: false, text: 'ok' }]);
  // The replies that were left out do not move the others.
  expect(reviewConversation(conversation, odd)).toEqual([{ state: 'same', label: 'Reply 1' }]);
});

it('subscribes with GraphQL through the same connection, shows its errors and only listens', async () => {
  const { w, field, press, asks, spy, project } = setup();
  project.environments[0]!.variables.push({ kind: 'plain', name: 'shop', value: '3' });
  await press('GraphQL');
  await field('Live address').setValue('ws://127.0.0.1:8809/graphql');
  await press('Connect');
  expect(w.get('[role="alert"]').text()).toContain('Write a subscription');
  await field('Subscription').setValue('subscription { added(password: "synthetic-only") { id } }');
  await press('Connect');
  expect(w.get('[role="alert"]').text()).toContain('Remove credentials');
  expect(asks).toEqual([]);
  await field('Subscription').setValue('subscription Added($shop: Int) { added(shop: $shop) { id } }');
  await field('Subscription variables').setValue('{"shop":{{shop}}}');
  spy.mockRejectedValueOnce({ code: 'invalidRequest', detail: 'Write one subscription. Send queries and changes as a request.' });
  await press('Connect');
  expect(w.get('[role="alert"]').text()).toContain('Write one subscription');
  const refusal = 'The server refused this subscription. Its answer is in the list.';
  spy.mockImplementationOnce(async (ask) => {
    asks.push(ask);
    return {
      connected: false,
      latest: 2,
      error: refusal,
      messages: [line(1, 'subscription { added { id } }', 'sent'), line(2, '[{"message":"No field"}]')],
    };
  });
  await press('Connect');
  expect(asks.find((ask) => ask.act === 'connect')).toMatchObject({
    protocol: 'graphql',
    url: 'ws://127.0.0.1:8809/graphql',
    query: 'subscription Added($shop: Int) { added(shop: $shop) { id } }',
    variables: '{"shop":3}',
    headers: [],
  });
  expect(w.get('[role="alert"]').text()).toBe(refusal);
  expect(w.find('[aria-label="Message text"]').exists()).toBe(false);
  await press('Keep conversation');
  expect(project.conversations![0]).toMatchObject({
    kind: 'graphql',
    variables: '{"shop":{{shop}}}',
    messages: [{ sent: false, text: '[{"message":"No field"}]' }],
  });
  w.unmount();
});

it('starts an inbox with a signature and answers in order, and never shows or keeps the signing secret', async () => {
  const { w, field, press, wait, asks, spy, project } = setup();
  await press('Webhook inbox');
  await field('Signature form').setValue('timed');
  await press('Start inbox');
  expect(w.get('[role="alert"]').text()).toContain('signing secret');
  await field('Signature header').setValue('Webhook-Signature');
  await field('Signing secret').setValue('synthetic-signer');
  await field('Inbox status').setValue(503);
  await press('Add answer');
  await field('Answer 2 wait').setValue(4000);
  await press('Start inbox');
  expect(w.get('[role="alert"]').text()).toContain('3000 ms');
  await field('Answer 2 wait').setValue(250);
  await field('Answer 2').setValue('synthetic-signer');
  await press('Start inbox');
  expect(w.get('[role="alert"]').text()).toContain('Remove credentials');
  await field('Answer 2').setValue('done');
  expect(asks).toEqual([]);
  await press('Start inbox');
  const signature = { scheme: 'timed', header: 'Webhook-Signature', secret: 'synthetic-signer' };
  expect(asks[0]).toMatchObject({ act: 'inbox', status: 503, signature, replies: [{ status: 200, body: 'done', delay: 250 }] });
  const delivery = { ...line(1, '{"id":7}', 'webhook'), method: 'POST', path: '/hook', status: 401, signature: 'old' as const };
  const leak = { ...delivery, id: 2, text: 'echo synthetic-signer', signature: 'valid' as const };
  spy.mockResolvedValueOnce({ connected: true, messages: [delivery, leak] });
  await wait();
  expect(w.text()).toContain('401 POST /hook');
  expect(w.html()).not.toContain('echo synthetic-signer');
  await w.get('[data-message="1"]').trigger('click');
  expect(field('Message').element.closest('article')!.textContent).toMatch(/Signature too old.*Answered\s+401/);

  const sign = vi.spyOn(transport, 'webhookTests').mockResolvedValue([]);
  await field('Address of your app').setValue('http://example.test');
  expect(
    w
      .findAll('button')
      .find((b) => b.text() === 'Make signature tests')!
      .attributes('disabled'),
  ).toBeDefined();
  await field('Address of your app').setValue('http://localhost:9000/');
  await press('Make signature tests');
  expect(sign.mock.calls[0]!.slice(2)).toEqual(['http://localhost:9000/', signature, 200, 401]);
  expect(w.emitted('tests')).toHaveLength(1);
  expect(JSON.stringify(serializable(project))).not.toContain('synthetic-signer');
  w.unmount();
});

it('turns a delivery into one request for each signature case, with the signatures only in this session', async () => {
  vi.spyOn(bridge, 'native', 'get').mockReturnValue(true);
  const { invoke } = await import('@tauri-apps/api/core');
  const mocked = vi.mocked(invoke).mockImplementation(async (_, args: any) => ({
    value: `made-for-${args.ask.body.length}-${args.ask.age}`,
  }));
  const session = createSession();
  const delivery = { ...line(1, '{"id":7}'), method: 'POST', path: '/hook' };
  const signature = { scheme: 'timed', header: 'X-Signature', secret: 'synthetic-signer' } as const;
  const make = async (item: LiveMessage) => transport.webhookTests(item, [], 'http://localhost:9000/', signature, 202, 403);
  expect(await make({ ...delivery, text: '{"password":"synthetic-only"}' })).toBeNull();
  expect(mocked).not.toHaveBeenCalled();
  session.addWebhookTests((await make(delivery))!);
  await nextTick();
  const made = session.project.value.requests.slice(1);
  expect(made.map((r) => [r.name, r.address, r.body, r.checks![0]!.value])).toEqual([
    ['Webhook · Signature valid', 'http://localhost:9000/hook', '{"id":7}', '202'],
    ['Webhook · Signature wrong', 'http://localhost:9000/hook', '{"id":7}', '403'],
    ['Webhook · No signature', 'http://localhost:9000/hook', '{"id":7}', '403'],
    ['Webhook · Signature too old', 'http://localhost:9000/hook', '{"id":7}', '403'],
  ]);
  expect(session.project.value.folders?.slice(1)).toEqual(Array(4).fill(['Webhook tests']));
  expect(made[2]!.headers).toEqual([]);
  // The request on screen can be sent at once, with the signature that was made for it.
  expect(session.ready.value.request.headers[0]).toEqual({ kind: 'plain', name: 'X-Signature', value: 'made-for-8-0' });
  expect(session.file.value).not.toMatch(/made-for|synthetic/);
  session.addWebhookTests((await make(delivery))!);
  expect(session.project.value.folders?.at(-1)).toEqual(['Webhook tests 2']);
});
