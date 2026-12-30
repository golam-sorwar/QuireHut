import { flushPromises, mount } from '@vue/test-utils';
import * as core from '@tauri-apps/api/core';
import { afterEach, expect, it, vi } from 'vitest';
import * as bridge from '@/lib/bridge';
import { clearedHistory } from '@/lib/store';
import ApiHistory from '@/components/devtools/api/ApiHistory.vue';
import FolderRun from '@/components/devtools/api/FolderRun.vue';
import SchemaHelp from '@/components/devtools/api/SchemaHelp.vue';
import { blankProject, blankRequest } from '@/components/devtools/api/request';
import { createSending } from '@/components/devtools/api/sending';
import { createSession, sessionKey } from '@/components/devtools/api/session';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
afterEach(() => {
  vi.restoreAllMocks();
});
const reply = { status: 200, elapsed: 1, bytes: 2, headers: [], body: '{}' };

it('identifies a send by its position in the project, separately from the request on both transports', async () => {
  const call = vi.spyOn(bridge, 'call').mockResolvedValue(reply as never);
  const session = createSession();
  const sending = createSending(session, () => false);
  session.addRequest();
  session.request.value.name = 'private-name';
  session.request.value.address = 'http://localhost/private-path';
  await sending.send();
  expect(call).toHaveBeenCalledWith('apiStudio', {
    ask: expect.objectContaining({ act: 'send', source: { send: 2 } }),
  });
  vi.spyOn(bridge, 'native', 'get').mockReturnValue(true);
  const invoke = vi.mocked(core.invoke).mockResolvedValue(reply);
  session.move(-1);
  session.request.value.address = 'https://localhost/private-path';
  await sending.send();
  expect(invoke).toHaveBeenCalledWith('api_send', {
    exchange: expect.objectContaining({
      source: { send: 1 },
      request: expect.not.objectContaining({ source: expect.anything() }),
    }),
  });
  expect(session.file.value).not.toContain('"source"');
});

it('keeps the project numbers in a folder run even when it skips the first request', async () => {
  const call = vi.spyOn(bridge, 'call').mockResolvedValue(reply as never);
  const project = blankProject();
  project.requests.push(blankRequest(), blankRequest());
  project.folders = [['Other'], ['Books'], ['Books']];
  const w = mount(FolderRun, { props: { project, selected: 1, environment: 0, secrets: new Map() } });
  for (const name of ['Review run', 'Run']) {
    await w
      .findAll('button')
      .find((button) => button.text().trim() === name)!
      .trigger('click');
    await flushPromises();
  }
  expect(call).toHaveBeenCalledTimes(2);
  for (const i of [1, 2])
    expect(call).toHaveBeenNthCalledWith(i, 'apiStudio', {
      ask: expect.objectContaining({ act: 'send', source: { run: i + 1 } }),
    });
  w.unmount();
});

it('distinguishes a schema lookup from sending the selected request', async () => {
  const call = vi.spyOn(bridge, 'call').mockResolvedValue(reply as never);
  const session = createSession();
  const w = mount(SchemaHelp, { props: { blocked: false }, global: { provide: { [sessionKey as symbol]: session } } });
  await w.get('button').trigger('click');
  await flushPromises();
  expect(call).toHaveBeenCalledWith('apiStudio', {
    ask: expect.objectContaining({ act: 'send', source: { schema: 1 } }),
  });
  w.unmount();
});

it('finds same-method attempts by number and action without guessing for older entries or exposing private text', async () => {
  const row = { ...reply, method: 'POST', at: 1700000000000, local: true, name: 'private-name', address: 'private-address' };
  const entries = [{ send: 1 }, { run: 2 }, { schema: 2 }, undefined, { send: 'private-token' }].map((source) => ({
    ...row,
    source,
  }));
  vi.spyOn(bridge, 'call').mockResolvedValue({ enabled: true, saved: true, entries } as never);
  const w = mount(ApiHistory);
  await flushPromises();
  const rows = () => w.findAll('button.branch').map((button) => button.text());
  expect(rows()[0]).toContain('Request 1');
  expect(rows()[1]).toContain('Request 2');
  expect(rows()[2]).toContain('Schema');
  expect(rows()[3]).not.toContain('Request');
  expect(w.html()).not.toContain('private-');
  await w.get('[aria-label="Search history"]').setValue('Request 2');
  expect(rows()).toHaveLength(2);
  await w.get('[aria-label="Search history"]').setValue('request 2 run');
  expect(rows()).toHaveLength(1);
  expect(w.get('.details').text()).not.toContain('Request 1');
  await w.get('button.branch').trigger('click');
  expect(w.get('.details').text()).toContain('Request 2');
  expect(w.get('.details').text()).toContain('Run');
  clearedHistory.value++;
  await flushPromises();
  expect(w.text()).not.toContain('POST');
  expect(w.find('[aria-label="Clear history"]').exists()).toBe(false);
  expect(w.get<HTMLInputElement>('[aria-label="Search history"]').element.value).toBe('');
  w.unmount();
});

it('never restores a history read that finishes after Clear', async () => {
  let finish!: () => void;
  vi.spyOn(bridge, 'call').mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = () => resolve({ enabled: true, saved: true, entries: [{ ...reply, method: 'POST' }] } as never);
      }),
  );
  const w = mount(ApiHistory);
  clearedHistory.value++;
  finish();
  await flushPromises();
  expect(w.text()).not.toContain('POST');
  expect(w.text()).toContain('No requests');
  w.unmount();
});
