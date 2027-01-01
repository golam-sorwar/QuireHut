import { flushPromises } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';

const saved = vi.hoisted(() => [] as { welcomeSeen: boolean }[]);
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string, args: { settings: { welcomeSeen: boolean } }) => {
    if (name === 'setSettings') saved.push(args.settings);
    return Promise.resolve(null);
  },
}));
import { activeId, greet, history, locked, opening, settings, show, tabs, welcome } from '@/lib/store';

beforeEach(() => {
  tabs.splice(1);
  activeId.value = 'home';
  history.value = [];
  settings.welcomeSeen = false;
  welcome.value = false;
  saved.length = 0;
});

it('a new installation is welcomed once, and only on a Mac', async () => {
  await greet(false);
  expect([welcome.value, saved.length]).toEqual([false, 0]);
  await greet(true);
  expect([welcome.value, saved.at(-1)?.welcomeSeen]).toEqual([true, true]);
  welcome.value = false;
  await greet(true);
  expect(welcome.value).toBe(false);
});

it('the welcome never covers work that is opened or was done before', async () => {
  await greet(true);
  show('settings');
  await flushPromises();
  expect(welcome.value).toBe(false);

  activeId.value = 'home';
  settings.welcomeSeen = false;
  history.value = [{} as (typeof history.value)[number]];
  await greet(true);
  expect([welcome.value, settings.welcomeSeen]).toEqual([false, true]);
});

it('the welcome gives way to a file that is opening and to its password', async () => {
  opening.set('a', 'report.pdf');
  await greet(true);
  expect(welcome.value).toBe(false);
  opening.clear();

  settings.welcomeSeen = false;
  await greet(true);
  expect(welcome.value).toBe(true);
  locked.value = {} as NonNullable<typeof locked.value>;
  await flushPromises();
  expect(welcome.value).toBe(false);
  locked.value = null;
});
