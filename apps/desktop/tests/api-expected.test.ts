import { mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import SendRequest from '@/components/devtools/api/SendRequest.vue';
import { createSession, sessionKey } from '@/components/devtools/api/session';
import type { Reply } from '@/components/devtools/api/checks';
import * as bridge from '@/lib/bridge';
import { MASKED_SECRET } from '@/lib/devtools';

afterEach(() => vi.restoreAllMocks());
const reply = (body: string, status = 200): Reply => ({
  body,
  status,
  bytes: body.length,
  elapsed: 2,
  headers: [['Set-Cookie', 'hidden-cookie']],
});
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
  };
  const save = async () => {
    await press('Expected');
    await press('Preview expected answer');
    await press('Save expected answer');
  };
  return { session, w, press, save };
}

it('requires review, saves only covered JSON in memory and never repeats the request', async () => {
  const call = vi.spyOn(bridge, 'call').mockRejectedValue(Error('No bridge calls expected'));
  const { session, w, press } = open(
    reply('{"token":{"id":"hidden-child"},"echo":"hidden%2Dvalue","hidden-value":1,"id":9007199254740993}'),
    ['hidden-value'],
  );
  const original = session.file.value;
  const write = vi.spyOn(Storage.prototype, 'setItem');
  await press('Expected');
  expect(w.text()).not.toContain('Save expected answer');
  await press('Preview expected answer');
  expect(w.get('pre').text()).toContain('9007199254740993');
  expect(w.get('pre').text()).toContain(MASKED_SECRET);
  expect(w.html()).not.toMatch(/hidden[-%]/);
  await press('Cancel');
  expect(w.text()).not.toContain('Forget expected answer');
  await press('Preview expected answer');
  await press('Save expected answer');
  await w.setProps({ response: null, busy: true });
  await w.setProps({ response: reply('{"id":9007199254740992,"token":"hidden-new"}'), secrets: [], busy: false });
  await press('Expected');
  expect(w.html()).not.toMatch(/hidden[-%]/);
  expect(w.text()).toContain('Expected: 9007199254740993');
  expect(w.text()).toContain('Now: 9007199254740992');
  await press('Ignore id');
  expect(w.html()).not.toMatch(/hidden[-%]/);
  await press('Restore id');
  expect(session.file.value).toBe(original);
  expect(call).not.toHaveBeenCalled();
  expect(write).not.toHaveBeenCalled();
  w.unmount();
});

it('ignores and restores exact paths across replies without hiding status, other list positions or literal dotted names', async () => {
  const { w, save, press } = open(reply('{"a.b":1,"a":{"b":2},"rows":[{"x/y~":1},{"x/y~":2}],"price":12.50}'));
  await save();
  await w.setProps({ response: reply('{"price":125e-1,"rows":[{"x/y~":3},{"x/y~":4}],"a":{"b":5},"a.b":6}', 503) });
  await press('Expected');
  expect(w.text()).toContain('4 field changes');
  await press('Ignore rows.0.x/y~');
  await press('Ignore a.b');
  expect(w.text()).toContain('2 field changes');
  expect(w.findAll('.change').map((row) => row.get('strong').text())).toEqual(['["a.b"]', 'rows.1.x/y~']);
  await w.setProps({ response: reply('{"price":12.5,"rows":[{"x/y~":7},{"x/y~":2}],"a":{},"a.b":1}', 503) });
  await press('Expected');
  expect(w.text()).toContain('Status 200 → 503');
  expect(w.text()).toContain('No other differences.');
  expect(w.text()).toContain('2 ignored');
  await press('Restore a.b');
  expect(w.get('.change').text()).toContain('removed');
  await press('Preview replacement');
  await press('Cancel');
  expect(w.text()).toContain('1 ignored');
  await press('Preview replacement');
  await press('Replace expected answer');
  expect(w.text()).toContain('No differences in the checked values.');
  expect(w.text()).not.toContain('1 ignored');
  await press('Forget expected answer');
  expect(w.text()).toContain('Preview expected answer');
  w.unmount();
});

it('previews only the differences ignored in this reply and keeps inactive choices available to restore', async () => {
  const { w, save, press } = open(reply('{"rows":[{"time":9007199254740993},{"time":null}],"old":null}'));
  await save();
  await w.setProps({ response: reply('{"rows":[{"time":9007199254740992},{"time":0}],"new":null}') });
  await press('Expected');
  await press('Ignore rows.0.time');
  await press('Ignore old');
  await press('Ignore new');
  const preview = () => w.get('[aria-label="Ignored fields"]');
  expect(w.get('.change').text()).toContain('rows.1.time');
  expect(w.text()).toContain('3 ignored');
  expect(preview().text()).toContain('Expected: 9007199254740993');
  expect(preview().text()).toContain('Now: 9007199254740992');
  expect(preview().text()).toMatch(/old · removed.*Expected: null.*Now: Missing/);
  expect(preview().text()).toMatch(/new · added.*Expected: Missing.*Now: null/);
  await w.setProps({ response: reply('{"rows":[{"time":42},{"time":null}],"old":null}', 404) });
  await press('Expected');
  expect(w.text()).toContain('Status 200 → 404');
  expect(w.text()).toContain('1 ignored');
  expect(preview().text()).toContain('Now: 42');
  expect(preview().text()).not.toContain('9007199254740992');
  expect(preview().text()).toContain('old · Not applied');
  expect(preview().text()).toContain('new · Not applied');
  await press('Restore new');
  await press('Restore rows.0.time');
  expect(w.text()).toContain('0 ignored');
  expect(w.get('.change').text()).toContain('Now: 42');
  expect(preview().text()).not.toContain('Now: 42');
  w.unmount();
});

it('finds ignored differences beyond the visible rows without hiding later changes or the whole answer', async () => {
  const { w, save, press } = open(reply('{}'));
  await save();
  await w.setProps({ response: reply('{"time":1}') });
  await press('Expected');
  await press('Ignore time');
  const many = Object.fromEntries(Array.from({ length: 101 }, (_, i) => ['item' + i, i]));
  await w.setProps({ response: reply(JSON.stringify({ ...many, time: 2 })) });
  await press('Expected');
  expect(w.text()).toContain('101 field changes');
  expect(w.text()).toContain('Showing the first 100');
  expect(w.findAll('.change')).toHaveLength(100);
  expect(w.get('[aria-label="Ignored fields"]').text()).toContain('Now: 2');
  await w.setProps({ response: reply('null') });
  await press('Expected');
  expect(w.text()).toContain('0 ignored');
  expect(w.get('.change').text()).toContain('Whole answer');
  expect(w.get('.change').find('button').exists()).toBe(false);
  w.unmount();
});

it('keeps the expected answer with the request and environment, not their positions or the mounted view', async () => {
  const original = open(reply('{"n":1}'));
  const session = original.session;
  await original.save();
  original.w.unmount();
  session.duplicate();
  const { w, press } = open(reply('{"n":2}'), [], session);
  await press('Expected');
  expect(w.text()).toContain('Preview expected answer');
  session.choose(0);
  await nextTick();
  expect(w.text()).toContain('Expected: 1');
  await press('Ignore n');
  session.addEnvironment();
  await nextTick();
  expect(w.text()).toContain('Preview expected answer');
  expect(w.text()).not.toContain('Ignored fields');
  session.environment.value = 0;
  await nextTick();
  expect(w.text()).toContain('1 ignored');
  await press('Restore n');
  expect(w.text()).toContain('Expected: 1');
  w.unmount();
  const reopened = open(reply('{"n":2}'));
  await reopened.press('Expected');
  expect(reopened.w.text()).toContain('Preview expected answer');
  reopened.w.unmount();
});

it('rechecks both sides and ignored labels when more secrets become known, invalidating pending approval', async () => {
  const { w, save, press } = open(reply('{"echo":"later-secret","later-name":1}'));
  await save();
  await w.setProps({ response: reply('{"echo":"normal","later-name":2}') });
  await press('Expected');
  await press('Ignore later-name');
  await press('Ignore echo');
  await press('Preview replacement');
  await w.setProps({ secrets: ['later-name', 'later-secret'] });
  expect(w.text()).not.toContain('Replace expected answer');
  expect(w.html()).not.toContain('later-');
  expect(w.text()).toContain(MASKED_SECRET);
  expect(w.get('[aria-label="Ignored fields"]').text()).toContain(MASKED_SECRET);
  await press('Restore covered field');
  expect(w.html()).not.toContain('later-');
  w.unmount();
});

it('refuses partial, binary, invalid and ambiguous JSON rather than comparing text or falling back to the original', async () => {
  const { w, save, press } = open(reply('{"ok":true}'));
  await save();
  for (const response of [
    { ...reply('1'), more: true },
    { ...reply('2'), binary: true },
    reply('{"ok":false'),
    reply('{"a":1,"a":2}'),
    reply('{"hidden-one":1,"hidden-two":2}'),
  ]) {
    await w.setProps({ response, secrets: ['hidden-one', 'hidden-two'] });
    await press('Expected');
    expect(w.text()).toContain('complete JSON answer');
    expect(w.text()).not.toContain('Preview replacement');
    expect(w.text()).not.toContain('No differences');
    expect(w.text()).not.toContain('hidden-');
    expect(w.text()).toContain('Forget expected answer');
  }
  w.unmount();
});
