import { expect, it, vi } from 'vitest';
import { blankProject, blankRequest } from '@/components/devtools/api/request';
import { treeRows, relocate, duplicateRequest } from '@/components/devtools/api/tree';
const response = {
  status: 201,
  bytes: 40,
  elapsed: 20,
  headers: [['X-Page', '2']],
  body: '{"data":[{"id":9007199254740993,"name":"River"}]}',
};
const check = (kind: string, field = '', value = '') => ({ kind, field, value });
import { flushPromises, mount } from '@vue/test-utils';
import ApiStudio from '@/components/devtools/api/ApiWorkspace.vue';
import * as bridge from '@/lib/bridge';
import { fromMenu } from './api-menu';
it('creates nested folders and captures a response for the next local request without saving it', async () => {
  const calls: any[] = [];
  const spy = vi.spyOn(bridge, 'call').mockImplementation((async (name: string, args: any) => {
    if (name === 'pickSave') return { grant: 'out' };
    calls.push(args.ask);
    if (args.ask.act === 'send') return response;
    return null;
  }) as typeof bridge.call);
  const w = mount(ApiStudio, { attachTo: document.body });
  try {
    const press = async (label: string) => {
      const b = w.findAll('button').find((b) => b.text().trim() === label || b.attributes('aria-label') === label);
      expect(b, label).toBeDefined();
      await b!.trigger('click');
      await flushPromises();
    };
    const get = (name: string) => w.get('[aria-label="' + name + '"]');
    await press('Notes');
    await get('Folder path').setValue('Users / New');
    await press('Before and after');
    await press('Use this value later');
    await get('Response field 1').setValue('data.0.id');
    await get('Keep as 1').setValue('order');
    await press('Send request');
    await press('New request');
    await get('Address').setValue('http://localhost/{{order}}');
    await press('Send request');
    expect(calls.at(-1)?.request?.address).toBe('http://localhost/9007199254740993');
    await press('Save project');
    const saved = calls.at(-1)?.project;
    expect(saved.folders[0]).toEqual(['Users', 'New']);
    expect(saved.requests[0].checks[0]).toEqual(check('capture', 'data.0.id', 'order'));
    expect(JSON.stringify(saved)).not.toContain('9007199254740993');
  } finally {
    w.unmount();
    spy.mockRestore();
  }
});
it('displays nested folders together and keeps their children together on rename or drop', () => {
  const p = blankProject();
  p.requests = [
    { ...blankRequest(), name: 'Read' },
    { ...blankRequest(), name: 'Log in' },
    { ...blankRequest(), name: 'Save' },
  ];
  p.folders = [['People', 'Customers'], ['Auth'], ['People']];
  p.groups = [{ path: ['Empty'] }, { path: ['People', 'Customers'], signIn: { slot: 'Session', kind: 'bearer' } }];
  const rows = () => treeRows(p, new Set(), '');
  const names = () => rows().map((x) => x.name);
  expect(names()).toEqual(['People', 'Customers', 'Read', 'Save', 'Auth', 'Log in', 'Empty']);
  expect(treeRows(p, new Set(['["People"]']), '').map((x) => x.name)).toEqual(['People', 'Auth', 'Log in', 'Empty']);
  expect(treeRows(p, new Set(), 'rea').map((x) => x.name)).toEqual(['People', 'Customers', 'Read']);
  expect(relocate(p, ['People'], ['People', 'Customers', 'Other'])).toBe(false);
  expect(relocate(p, ['People'], ['Empty', 'Profile'])).toBe(true);
  expect(p.folders[0]).toEqual(['Empty', 'Profile', 'Customers']);
  expect(p.groups[1]!.path).toEqual(['Empty', 'Profile', 'Customers']);
  expect(p.groups[1]!.signIn?.slot).toBe('Session');
});
it('duplicates a request with its checks and secret placeholders without sharing mutable data', () => {
  const p = blankProject();
  p.folders = [['People']];
  p.requests[0]!.checks = [check('status', '', '200')];
  p.requests[0]!.headers = [{ kind: 'secret', name: 'Authorization' }];
  duplicateRequest(p, 0);
  expect(p.requests[1]!.headers).toEqual(p.requests[0]!.headers);
  expect(p.requests[1]!.headers[0]).not.toBe(p.requests[0]!.headers[0]);
  p.requests[1]!.checks![0]!.value = '404';
  expect(p.requests[0]!.checks![0]!.value).toBe('200');
  expect(p.folders).toEqual([['People'], ['People']]);
});
it('sends from the keyboard, resizes and finds or duplicates a request by name', async () => {
  const call = vi.spyOn(bridge, 'call').mockResolvedValue(response);
  const w = mount(ApiStudio, { attachTo: document.body });
  try {
    await w.get('[aria-label="Address"]').trigger('keydown', { key: 'Enter', ctrlKey: true });
    await flushPromises();
    expect(call).toHaveBeenCalledWith('apiStudio', expect.objectContaining({ ask: expect.objectContaining({ act: 'send' }) }));
    const splitter = w.get('[aria-label="Request width"]');
    await splitter.trigger('keydown', { key: 'ArrowRight' });
    expect(Number(splitter.attributes('aria-valuenow'))).toBeGreaterThan(50);
    await w.get('[data-request="0"]').trigger('keydown', { key: 'F2' });
    await flushPromises();
    await w.get('[aria-label="Request name"]').setValue('Students');
    await w.get('[aria-label="Request name"]').trigger('keydown', { key: 'Enter' });
    await fromMenu(w, 'View', 'Find requests');
    expect(document.activeElement).toBe(w.get('[aria-label="Search requests"]').element);
    await w.get('[aria-label="Search requests"]').setValue('stud');
    const row = w.get('[data-request="0"]');
    await row.trigger('keydown', { key: 'd', ctrlKey: true });
    expect(w.find('[data-request="1"]').exists()).toBe(true);
  } finally {
    w.unmount();
    call.mockRestore();
  }
});
