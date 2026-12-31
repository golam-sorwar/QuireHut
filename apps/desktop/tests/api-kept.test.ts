import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import * as bridge from '@/lib/bridge';
import { MASKED_SECRET } from '@/lib/devtools';
import { clearedHistory } from '@/lib/store';
import ApiHistory from '@/components/devtools/api/ApiHistory.vue';
import CheckEditor from '@/components/devtools/api/CheckEditor.vue';
import type { Reply } from '@/components/devtools/api/checks';
import { keptBody } from '@/components/devtools/api/kept';
import { rearrange } from '@/components/devtools/api/runner';
import { blankRequest } from '@/components/devtools/api/request';
import SendRequest from '@/components/devtools/api/SendRequest.vue';
import { createSession, sessionKey } from '@/components/devtools/api/session';

afterEach(() => vi.restoreAllMocks());
const reply = (body: string, more: Partial<Reply> = {}): Reply => ({
  body,
  status: 200,
  bytes: body.length,
  elapsed: 2,
  headers: [
    ['Set-Cookie', 'hidden-cookie'],
    ['X-Echo', 'hidden-value'],
    ['Content-Type', 'application/json'],
  ],
  ...more,
});
/** Stands in for the store on disk, which has tests of its own. */
function store() {
  let kept: { id: string; answer: any }[] = [];
  const asks: any[] = [];
  vi.spyOn(bridge, 'call').mockImplementation((async (name: string, { ask }: any) => {
    if (name !== 'apiStudio') return null;
    asks.push(ask);
    if (ask.act === 'keepAnswer') return void kept.unshift({ id: 'k' + kept.length, answer: ask.answer });
    if (ask.act === 'keptAnswers')
      return kept.map(({ id, answer }) => ({ ...answer, id, at: 1700000000000, bytes: answer.body.length }));
    if (ask.act === 'keptAnswer') {
      const found = kept.find((item) => item.id === ask.id);
      if (!found) throw new bridge.AppError({ code: 'invalidRequest', detail: 'This answer is no longer kept.' });
      return found.answer;
    }
    if (ask.act === 'dropAnswer') kept = kept.filter((item) => item.id !== ask.id);
    if (ask.act === 'clearHistory') kept = [];
    if (ask.act === 'history') return { enabled: true, saved: true, answers: !!kept.length, entries: [] };
    return true;
  }) as typeof bridge.call);
  return asks;
}
function open(response: Reply, secrets: string[] = [], session = createSession()) {
  const w = mount(SendRequest, {
    global: { provide: { [sessionKey]: session } },
    props: {
      response,
      previous: null,
      environment: session.environmentId.value,
      secrets,
      checks: [],
      busy: false,
      curl: '',
      problem: '',
    },
  });
  const press = async (name: string) => {
    const button = w.findAll('button').find((b) => (b.attributes('aria-label') ?? b.text()) === name);
    expect(button, name).toBeDefined();
    await button!.trigger('click');
    await flushPromises();
  };
  return { w, press, session };
}

it('keeps a raw reply only after its preview was accepted, and compares with it after a restart', async () => {
  const asks = store();
  const body = '{ "id": 9007199254740993,\r\n  "echo": "hidden-value" }';
  const first = open(reply(body), ['hidden-value']);
  await first.press('Expected');
  expect(asks).toEqual([]);
  await first.press('Keep reply on this computer');
  expect(first.w.get('[aria-label="Reply to keep"]').text()).toContain(MASKED_SECRET);
  await first.press('Cancel');
  expect(asks).toEqual([]);
  await first.press('Keep reply on this computer');
  await first.press('Keep reply');
  expect(asks[0]).toMatchObject({ act: 'keepAnswer', answer: { status: 200, method: 'GET', request: 'New request' } });
  expect(asks[0].answer.headers).toEqual([['Content-Type', 'application/json']]);
  expect(JSON.stringify(asks[0].answer)).not.toContain('hidden-');
  first.w.unmount();

  const next = open(reply('{"id":9007199254740992,"echo":"other"}'));
  await next.press('Expected');
  await next.press('Show kept replies');
  await next.press('View reply 1');
  expect(next.w.get('[aria-label="Kept reply"]').text()).toContain('9007199254740993');
  await next.press('Compare with reply 1');
  expect(next.w.text()).toContain('Expected: 9007199254740993');
  expect(next.w.text()).toContain('Now: 9007199254740992');
  // Clearing takes the list, the open reply and the comparison made from it.
  clearedHistory.value++;
  await flushPromises();
  expect(next.w.text()).not.toContain('9007199254740993');
  expect(next.w.find('[aria-label="Kept reply"]').exists()).toBe(false);
  next.w.unmount();
});

it('deletes kept replies from API history even when no request is listed there', async () => {
  const asks = store();
  const { w, press } = open(reply('{"id":1}'));
  await press('Expected');
  await press('Keep reply on this computer');
  await press('Keep reply');
  expect(w.text()).toContain('Delete');
  const history = mount(ApiHistory);
  await flushPromises();
  await history.get('[aria-label="Clear history"]').trigger('click');
  expect(history.text()).toContain('kept replies');
  await history.get('[aria-label="Clear API history"]').trigger('click');
  await flushPromises();
  expect(asks.at(-1)).toEqual({ act: 'clearHistory' });
  expect(w.find('[aria-label="Delete reply 1"]').exists()).toBe(false);
  expect(history.find('[aria-label="Clear history"]').exists()).toBe(false);
  await press('Show kept replies');
  expect(w.text()).toContain('No replies are kept.');
  history.unmount();
  w.unmount();
});

it('keeps text as it was written unless something is covered, and refuses what it cannot check', async () => {
  const table = 'name,colour\r\nAda,blue\r\n';
  expect(keptBody(table, [])).toBe(table);
  expect(keptBody(table, ['blue'])).not.toContain('blue');
  expect(keptBody('name,passwd\r\nAda,lavender', [])).not.toContain('lavender');
  expect(keptBody('{"password":"synthetic-only"}', [])).not.toContain('synthetic-only');
  expect(keptBody('{"broken":"synthetic-only"', [])).toBeUndefined();
  const asks = store();
  const { w, press } = open(reply('{"broken":'));
  await press('Expected');
  await press('Keep reply on this computer');
  expect(w.text()).toContain('can’t be checked for secrets');
  await w.setProps({ response: reply('1', { binary: true }) });
  await press('Expected');
  expect(w.text()).toContain('Only a complete text reply');
  expect(asks).toEqual([]);
  w.unmount();
});

it('moves and removes a request without touching the checks of another one', () => {
  const { project } = createSession();
  const check = (value: string) => ({ kind: 'status', field: '', value });
  project.value.requests = ['1', '2', '3'].map((name) => ({ ...blankRequest(), name, checks: [check('20' + name)] }));
  const pairs = () => project.value.requests.map((r) => r.name + ':' + r.checks?.map((c) => c.value));
  rearrange(project.value, 2, 0);
  expect(pairs()).toEqual(['3:203', '1:201', '2:202']);
  rearrange(project.value, 1);
  expect(pairs()).toEqual(['3:203', '2:202']);
});

it('tells about checks that belong to no request and lets the person add or remove them', async () => {
  const { project } = createSession();
  const stray = [{ kind: 'status', field: '', value: '404' }];
  project.value.checks = [[], stray];
  const w = mount(CheckEditor, { props: { project: project.value, index: 0, capture: false } });
  expect(w.text()).toContain('1 check belongs to no request');
  const press = (name: string) =>
    w
      .findAll('button')
      .find((b) => b.text() === name)!
      .trigger('click');
  await press('Add them to this request');
  expect(project.value.requests[0]!.checks).toEqual(stray);
  expect(project.value.checks).toBeUndefined();
  expect(w.text()).not.toContain('belongs to no request');
  project.value.checks = [stray];
  await flushPromises();
  await press('Remove them');
  expect(project.value.checks).toBeUndefined();
  expect(project.value.requests[0]!.checks).toEqual(stray);
  w.unmount();
});
