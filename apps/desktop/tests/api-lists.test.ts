import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { h } from 'vue';
import ApiHistory from '@/components/devtools/api/ApiHistory.vue';
import ApiStudio from '@/components/devtools/api/ApiWorkspace.vue';
import { mock } from '@/components/devtools/api/mock';
import MockServer from '@/components/devtools/api/MockServer.vue';
import SampleData from '@/components/devtools/api/SampleData.vue';
import * as bridge from '@/lib/bridge';
import { fromMenu } from './api-menu';

beforeEach(() => {
  localStorage.clear();
  Object.defineProperty(window, 'innerWidth', { value: 1280, configurable: true });
});
afterEach(() => {
  mock.port = null;
  vi.restoreAllMocks();
});
const entries = [
  { local: true, method: 'POST', at: 1700000000000, elapsed: 38, bytes: 1024, status: 201 },
  { local: false, method: 'GET', at: 1600000000000, elapsed: 5, bytes: 12, status: 404 },
];
function studio(history: () => unknown = () => ({ enabled: true, saved: true, entries })) {
  const asked: string[] = [];
  vi.spyOn(bridge, 'call').mockImplementation((async (name: string, args: any) => {
    if (name === 'pickSave') return { grant: 'out' };
    asked.push(args?.ask?.act);
    if (args?.ask?.act === 'history') return history();
    return args?.ask?.act === 'save' || args?.ask?.act === 'update' ? { name: 'Shop.api.json', handle: 'shop' } : null;
  }) as typeof bridge.call);
  const w = mount(ApiStudio, {
    attachTo: document.body,
    slots: {
      samples: (props: any) => h(SampleData, props),
      server: (props: any) => h(MockServer, props),
    },
  });
  const get = (name: string) => w.get('[aria-label="' + name + '"]');
  const press = async (name: string) => {
    await get(name).trigger('click');
    await flushPromises();
  };
  const tab = (name: string) => press(name);
  return { w, get, press, tab, asked };
}
const rows = (list: any) => list.findAll('.rows [aria-pressed]').map((b: any) => b.text());

it('gives every area with a list the same place, a search field and one way to add', async () => {
  const { w, get, press, tab } = studio();
  const areas = [
    ['Requests', 'Request list', 'Search requests', 'New request', 2],
    ['Environments', 'Environment list', 'Search environments', 'Add environment', 2],
    ['Mock server', 'Routes', 'Search routes', 'Add route', 1],
    ['Sample data', 'Sample tables', 'Search tables', 'Add table', 1],
  ] as const;
  for (const [area, label, search, add, count] of areas) {
    await tab(area);
    const list = get(label);
    expect(list.classes()).toContain('rail');
    expect(list.get('input[type="search"]').attributes('aria-label')).toBe(search);
    expect(list.findAll('[aria-label="' + add + '"]')).toHaveLength(1);
    await list.get('[aria-label="' + add + '"]').trigger('click');
    await flushPromises();
    await flushPromises();
    if (area === 'Requests') await get('Request name').trigger('keydown', { key: 'Enter' });
    expect(rows(list)).toHaveLength(count);
    await get(search).setValue('zebra');
    expect(list.text()).toContain('Nothing found');
    expect(rows(list)).toHaveLength(0);
    await list
      .findAll('button')
      .find((b) => b.text() === 'Clear search')!
      .trigger('click');
    expect(rows(list)).toHaveLength(count);
    expect(document.activeElement).toBe(get(search).element);
  }
  await press('History');
  expect(w.findAll('[aria-label="Search history"]')).toHaveLength(1);
  w.unmount();
});
it('moves from the search into the list and back with the arrow keys', async () => {
  const { w, get, press, tab } = studio();
  await tab('Environments');
  await press('Add environment');
  const list = get('Environment list');
  const buttons = () => list.findAll('.rows button');
  await get('Search environments').trigger('keydown', { key: 'ArrowDown' });
  expect(document.activeElement).toBe(buttons()[0]!.element);
  await buttons()[0]!.trigger('keydown', { key: 'ArrowDown' });
  expect(document.activeElement).toBe(buttons()[1]!.element);
  await buttons()[1]!.trigger('keydown', { key: 'ArrowUp' });
  await buttons()[0]!.trigger('keydown', { key: 'ArrowUp' });
  expect(document.activeElement).toBe(get('Search environments').element);
  w.unmount();
});
it('finds an environment by the name of its variable and a table by its field', async () => {
  const { w, get, press, tab } = studio();
  await tab('Environments');
  await press('Add environment');
  await get('Environment name').setValue('Far away');
  await w
    .findAll('button')
    .find((b) => b.text() === 'Add variable')!
    .trigger('click');
  await get('Variable 1 name').setValue('harbour');
  await get('Search environments').setValue('harb');
  expect(rows(get('Environment list'))).toEqual([expect.stringContaining('Far away')]);
  await tab('Sample data');
  await w
    .findAll('button')
    .find((b) => b.text() === 'Create linked tables')!
    .trigger('click');
  await get('Search tables').setValue('amount');
  expect(rows(get('Sample tables'))).toEqual([expect.stringContaining('orders')]);
  w.unmount();
});
it('shows a new request although the search would leave it out', async () => {
  const { w, get, press } = studio();
  await get('Search requests').setValue('nothing like it');
  await press('New request');
  await flushPromises();
  expect(w.find('[aria-label="Request name"]').exists()).toBe(true);
  w.unmount();
});
it('lies over the work in a narrow window and gives the focus back', async () => {
  Object.defineProperty(window, 'innerWidth', { value: 700, configurable: true });
  const { w, get, press, tab } = studio();
  await tab('Environments');
  const button = get('Show list');
  (button.element as HTMLElement).focus();
  await press('Show list');
  expect(get('Environment list').classes()).toContain('shown');
  (get('Search environments').element as HTMLElement).focus();
  await get('Search environments').trigger('keydown', { key: 'Escape' });
  expect(get('Environment list').classes()).not.toContain('shown');
  expect(document.activeElement).toBe(button.element);
  await press('Show list');
  await get('Environment list').get('.rows button').trigger('click');
  expect(get('Environment list').classes()).not.toContain('shown');
  w.unmount();
});
it('offers a new request once: in the list, or among the tools while the list is closed', async () => {
  const { w, press } = studio();
  const shown = () =>
    w
      .findAll('[aria-label="New request"]')
      .filter((b) => !b.element.closest('.rail.closed'))
      .map((b) => !!b.element.closest('.rail'));
  expect(shown()).toEqual([true]);
  await press('Show list');
  expect(shown()).toEqual([false]);
  w.unmount();
});
it('keeps New, Open and Export in the File menu and shows none of them twice', async () => {
  const { w } = studio();
  for (const name of ['New project', 'Open project', 'Export project'])
    expect(w.findAll('[aria-label="' + name + '"]')).toHaveLength(0);
  await w.get('[data-title="File"]').trigger('click');
  const names = w.findAll('.functions button').map((b) => b.text());
  for (const name of ['New project', 'Open project', 'Save project', 'Export project'])
    expect(names.some((text) => text.startsWith(name))).toBe(true);
  w.unmount();
});
it('saves beside Send and says when there is nothing to save', async () => {
  const { w, get, press, asked } = studio();
  const save = () => w.get('.address [aria-label="Save project"]');
  // A project that is in no file yet can be saved as it is.
  expect(save().attributes('aria-disabled')).toBeUndefined();
  await press('Save project');
  expect(asked.filter((a) => a === 'save')).toHaveLength(1);
  expect(save().attributes('aria-disabled')).toBe('true');
  expect(save().attributes('title')).toBe('Nothing to save');
  await save().trigger('click');
  await flushPromises();
  expect(w.text()).toContain('Nothing to save. The project has not changed.');
  expect(asked).not.toContain('update');
  await get('Address').setValue('http://127.0.0.1:8080/two');
  expect(save().attributes('aria-disabled')).toBeUndefined();
  await save().trigger('click');
  await flushPromises();
  expect(asked.filter((a) => a === 'update')).toHaveLength(1);
  w.unmount();
});
it('finds a reply in the history and shows its facts beside the list', async () => {
  const { w, get, tab } = studio();
  await tab('History');
  const list = get('Recent requests');
  expect(rows(list)).toHaveLength(2);
  await get('Search history').setValue('404 other');
  expect(rows(list)).toEqual([expect.stringContaining('Not found')]);
  await list.get('.rows button').trigger('click');
  const facts = w.get('.api-history .details').text();
  expect(facts).toContain('Other server');
  expect(facts).toContain('5 ms');
  w.unmount();
});
it('says that history is being read, and offers to try again when that fails', async () => {
  let finish = (_: unknown) => {},
    refuse = () => {};
  vi.spyOn(bridge, 'call').mockImplementation(
    () =>
      new Promise((done, fail) => {
        finish = done;
        refuse = () => fail(new Error());
      }) as never,
  );
  const w = mount(ApiHistory);
  await flushPromises();
  expect(w.get('.state').attributes('aria-busy')).toBe('true');
  refuse();
  await flushPromises();
  expect(w.get('[role="alert"]').text()).toContain('Couldn’t update API history');
  await w
    .findAll('button')
    .find((b) => b.text() === 'Try again')!
    .trigger('click');
  finish({ enabled: true, saved: true, entries: [] });
  await flushPromises();
  expect(w.text()).toContain('No requests yet');
  w.unmount();
});
it('marks each section that holds something, also variables of a GraphQL question', async () => {
  const { w, get } = studio();
  const section = (name: string) => w.get('[aria-label="Request sections"] [aria-label="' + name + '"]');
  const mark = (name: string) => section(name).attributes('data-count');
  expect(['Body', 'Sign-in', 'Before and after', 'Notes'].map(mark)).toEqual([undefined, undefined, undefined, undefined]);
  await section('Body').trigger('click');
  await get('Body type').setValue('graphql');
  await get('GraphQL variables').setValue('{"id":1}');
  expect(mark('Body')).toBe('');
  expect(section('Body').attributes('title')).toBe('Body · Has content');
  await section('Sign-in').trigger('click');
  await get('Sign-in method').setValue('bearer');
  await get('Secret variable').setValue('personal');
  await w
    .findAll('button')
    .find((b) => b.text() === 'Apply sign-in')!
    .trigger('click');
  expect(mark('Sign-in')).toBe('');
  await section('Before and after').trigger('click');
  expect(w.text()).toContain('After the answer');
  await w
    .findAll('button')
    .find((b) => b.text() === 'Use this value later')!
    .trigger('click');
  expect(mark('Before and after')).toBe('1');
  // The code is made from the request, so a mark on it would say nothing.
  expect(mark('Code')).toBeUndefined();
  w.unmount();
});
it('reaches the list, the console and new environments through the menus', async () => {
  const { w } = studio();
  await fromMenu(w, 'View', 'Show list');
  expect(w.get('[aria-label="Request list"]').classes()).toContain('closed');
  await fromMenu(w, 'View', 'Console');
  expect(w.find('section[aria-label="Console"]').exists()).toBe(true);
  await fromMenu(w, 'Request', 'Add environment');
  expect(w.get<HTMLInputElement>('[aria-label="Environment name"]').element.value).toBe('Environment 2');
  w.unmount();
});

it('moves requests and folders into a folder and out again from the menu, but never a folder into itself', async () => {
  const { w } = studio();
  const setup = async (path: string) => {
    await w.get('[aria-label="New folder"]').trigger('click');
    await flushPromises();
    await w.get('[aria-label="Folder name"]').setValue(path);
    await w
      .findAll('button')
      .find((b) => b.text() === 'Save folder')!
      .trigger('click');
    await flushPromises();
  };
  const row = (name: string) => w.findAll('[data-tree]').find((b) => b.get('.clip').text() === name)!;
  const level = (name: string) => parseInt((row(name).element as HTMLElement).style.paddingLeft);
  const button = (label: string) =>
    [...document.querySelectorAll<HTMLButtonElement>('.context-menu button')].find(
      (b) => b.getAttribute('aria-label') === label,
    )!;
  const move = async (name: string) => {
    (row(name).element as HTMLElement).focus();
    await row(name).trigger('keydown', { key: 'F10', shiftKey: true });
    await flushPromises();
    button('Move to folder').click();
    await flushPromises();
  };
  try {
    await setup('People');
    await setup('Orders');
    const request = w.get('[data-request="0"] .clip').text();
    const flat = level('People');

    await move(request);
    expect(button('Top level').disabled).toBe(true);
    button('Orders').click();
    await flushPromises();
    expect(level(request)).toBeGreaterThan(flat);
    expect(document.activeElement).toBe(row(request).element);

    await move('Orders');
    expect(button('Orders').disabled).toBe(true);
    button('People').click();
    await flushPromises();
    expect(level('Orders')).toBeGreaterThan(flat);
    expect(document.activeElement).toBe(row('Orders').element);

    await move('People');
    expect(button('People').disabled).toBe(true);
    expect(button('People / Orders').disabled).toBe(true);
    document.querySelector('.context-menu')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    await flushPromises();

    await move('Orders');
    button('Top level').click();
    await flushPromises();
    expect(level('Orders')).toBe(flat);
    await move(request);
    button('Top level').click();
    await flushPromises();
    expect(level(request)).toBe(flat);
  } finally {
    w.unmount();
  }
});
