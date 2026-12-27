import { flushPromises, mount, shallowMount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

const answers = vi.hoisted(() => new Map<string, unknown>());
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string) => Promise.resolve(answers.has(name) ? answers.get(name) : name === 'history' ? [] : null),
}));

import App from '@/App.vue';
import { findAnything } from '@/lib/search';
import { activeId, batchPane, jobs, notices, openSearched, openTool, settings, tabs, togglePin } from '@/lib/store';
import { refreshTransfers, unfinished } from '@/lib/transfers';
import HomeView from '@/views/HomeView.vue';
import ToolsView from '@/views/ToolsView.vue';

const work = (job: string, state = 'running') => jobs.set(job, { job, state, items: [] } as never);
const app = () => shallowMount(App, { attachTo: document.body });
const pins = settings.pins;

beforeEach(() => {
  activeId.value = 'home';
  tabs.splice(1);
  batchPane.value = 'setup';
  settings.pins = [];
  settings.sidebarCollapsed = false;
  notices.splice(0);
  answers.clear();
});
afterEach(() => {
  jobs.clear();
  unfinished.value = [];
  settings.pins = pins;
  document.body.innerHTML = '';
});

it('has no Batch in the menu, whether or not something runs', async () => {
  const w = app();
  try {
    const names = () => w.findAll('nav.side ul button').map((b) => b.attributes('aria-label'));
    expect(names()).toEqual(['Home', 'All tools', 'History', 'Settings']);
    work('one');
    await flushPromises();
    expect(names()).toEqual(['Home', 'All tools', 'History', 'Running 1', 'Settings']);
  } finally {
    w.unmount();
  }
});

it('keeps Batch in All tools and in every search, and opens it from there', async () => {
  const w = mount(ToolsView, { attachTo: document.body });
  try {
    const card = () => w.findAll('.card').find((c) => c.text().includes('Batch and recipes'));
    await card()!.trigger('click');
    expect(activeId.value).toBe('batch');
    await w.get('input[type="search"]').setValue('batch');
    expect(w.get('.card').text()).toContain('Batch and recipes');
    expect(findAnything('recipe').rows.map((r) => r.key)).toContain('batch');
    activeId.value = 'home';
    openSearched('running', 'batch');
    expect([activeId.value, batchPane.value]).toEqual(['batch', 'running']);
  } finally {
    w.unmount();
  }
});

it('opens Batch where a new one is set up, and leaves an open one as it is', () => {
  batchPane.value = 'running';
  openTool('batch');
  expect([activeId.value, batchPane.value]).toEqual(['batch', 'setup']);
  batchPane.value = 'running';
  openTool('batch');
  expect(batchPane.value).toBe('running');
});

it.each([false, true])('shows what runs with its number, opens the list and goes away (collapsed: %s)', async (narrow) => {
  settings.sidebarCollapsed = narrow;
  const w = app();
  try {
    const entry = () => w.find('nav.side button[aria-label^="Running"]');
    expect(entry().exists()).toBe(false);
    work('one');
    work('two', 'queued');
    await flushPromises();
    expect(entry().attributes('aria-label')).toBe('Running 2');
    expect(entry().get('.count').text()).toBe('2');
    expect(entry().element.closest('ul')?.classList).toContain('low');
    await entry().trigger('click');
    expect([activeId.value, batchPane.value]).toEqual(['batch', 'running']);
    expect(entry().attributes('aria-current')).toBe('page');
    work('one', 'completed');
    work('two', 'cancelled');
    await flushPromises();
    expect(entry().exists()).toBe(false);
  } finally {
    w.unmount();
  }
});

it('stays while it has the focus, and says that the work is over', async () => {
  work('one');
  const w = app();
  try {
    const entry = w.get<HTMLButtonElement>('nav.side .low button');
    entry.element.focus();
    await flushPromises();
    work('one', 'completed');
    await flushPromises();
    expect(document.activeElement).toBe(entry.element);
    expect(entry.attributes('aria-label')).toBe('Finished');
    expect(entry.find('.count').exists()).toBe(false);
    w.get<HTMLButtonElement>('nav.side button[aria-label="Settings"]').element.focus();
    await flushPromises();
    expect(w.findAll('nav.side .low button')).toHaveLength(1);
    expect(document.activeElement?.getAttribute('aria-label')).toBe('Settings');
  } finally {
    w.unmount();
  }
});

it('marks a pinned Batch, or the running work, but never both', async () => {
  togglePin('batch');
  work('one');
  const w = app();
  try {
    const marked = () => w.findAll('nav.side [aria-current="page"]').map((b) => b.attributes('aria-label'));
    await w.get('nav.side button[aria-label="Batch and recipes"]').trigger('click');
    expect(marked()).toEqual(['Batch and recipes']);
    await w.get('nav.side button[aria-label^="Running"]').trigger('click');
    expect(marked()).toEqual(['Running 1']);
  } finally {
    w.unmount();
  }
});

it('opens the running work with its shortcut', async () => {
  const w = app();
  try {
    for (const mod of [{ ctrlKey: true }, { metaKey: true }])
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', ...mod }));
    expect([activeId.value, batchPane.value]).toEqual(['batch', 'running']);
  } finally {
    w.unmount();
  }
});

it('offers the running work after an unfinished batch goes on', async () => {
  answers.set('transfers', []);
  answers.set('interruptedTransfers', []);
  answers.set('unfinished', [{ id: 'u', name: 'holiday', done: 1, files: 3, folder: 'Pictures' }]);
  answers.set('resume', 'job');
  answers.set('snapshot', { job: 'job', state: 'running', items: [] });
  await refreshTransfers();
  const w = mount(HomeView, { attachTo: document.body });
  try {
    await w.get('button[aria-label^="Finish the batch"]').trigger('click');
    await flushPromises();
    const said = notices.find((n) => n.title === 'The rest is being worked on');
    expect(said?.text).not.toContain('menu');
    said!.action!.run();
    expect([activeId.value, batchPane.value]).toEqual(['batch', 'running']);
  } finally {
    w.unmount();
  }
});
