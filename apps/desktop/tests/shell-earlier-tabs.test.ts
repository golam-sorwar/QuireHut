import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import type { EarlierTab } from '@/bindings/EarlierTab';
import type { LastTabsAsk } from '@/bindings/LastTabsAsk';
import type { OpenedFile } from '@/bindings/OpenedFile';

const bridge = vi.hoisted(() => ({
  asked: [] as unknown[],
  earlier: [] as unknown[],
  emit: (_: unknown) => {},
  settings: { keepRecents: true } as object,
}));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string, args: { ask: { act: string }; handle?: string }) => {
    if (name === 'lastTabs') {
      bridge.asked.push(args.ask);
      return Promise.resolve(args.ask.act === 'list' ? bridge.earlier : null);
    }
    if (name === 'inspect') return Promise.resolve({ ...file(args.handle!), info: { type: 'pdf' } });
    return Promise.resolve({ settings: bridge.settings, unsaved: [], history: [] }[name] ?? null);
  },
  windowDo: () => Promise.resolve(),
  listen: (f: (e: unknown) => void) => {
    bridge.emit = f;
    return Promise.resolve();
  },
}));
import * as store from '@/lib/store';
import HomeView from '@/views/HomeView.vue';

function file(name: string): OpenedFile {
  return { handle: name, name, revision: '1', bytes: 10, info: null, error: null };
}
const earlier = (title: string, tool: string | null, opened: OpenedFile | null, missing = false): EarlierTab => ({
  id: title,
  kind: tool ? 'tool' : 'document',
  tool,
  title,
  file: opened,
  missing,
});
const kept = () => (bridge.asked as LastTabsAsk[]).filter((a) => a.act === 'keep').at(-1);
beforeEach(() => {
  bridge.asked.length = 0;
  store.notices.splice(0);
});

it('offers earlier tabs quietly, opens them only when asked and names a file that is gone', async () => {
  bridge.earlier = [
    earlier('orders.csv', 'data-studio', file('orders.csv')),
    earlier('gone.pdf', null, null, true),
    earlier('Notes & Reminders', 'notes', null),
  ];
  await store.start();
  await flushPromises();
  const w = mount(HomeView, { attachTo: document.body });
  const offer = w.get('[aria-labelledby=earlier]');
  expect(store.tabs).toHaveLength(1);
  expect(offer.text()).toContain('gone.pdfMoved, renamed or deleted since');
  expect(offer.findAll('.recent-open').filter((e) => e.element.tagName === 'BUTTON')).toHaveLength(2);
  await offer
    .findAll('button')
    .find((b) => b.text() === 'Open both again')!
    .trigger('click');
  await vi.waitFor(() => expect(store.notices.at(-1)?.text).toContain('gone.pdf'));
  expect(store.tabs.slice(1).map((t) => t.title)).toEqual(['orders.csv', 'Notes & Reminders']);
  await flushPromises();
  expect(w.find('[aria-labelledby=earlier]').exists()).toBe(false);
  // The offer is spent, and what is open now is noted in its place.
  expect(kept()).toMatchObject({
    tabs: [
      { kind: 'tool', tool: 'data-studio', title: 'orders.csv', handle: 'orders.csv' },
      { kind: 'tool', tool: 'notes', title: 'Notes & Reminders' },
    ],
  });
  w.unmount();
});

it('never sends typed requests, names of unsaved documents or tabs from before the history was cleared', async () => {
  vi.useFakeTimers();
  try {
    store.tabs.push(
      { id: 'c', kind: 'tool', tool: 'command', title: 'remove the name Ada', files: [] },
      { id: 'm', kind: 'tool', tool: 'markdown-studio', title: 'My diary.md', files: [] },
      { id: 's', kind: 'tool', tool: 'merge', title: '2 files', files: [file('a.pdf'), file('b.pdf')] },
      { id: 'p', kind: 'tool', tool: 'split', title: 'plan.pdf', files: [file('plan.pdf')] },
    );
    await nextTick();
    await vi.advanceTimersByTimeAsync(500);
    const sent = JSON.stringify(bridge.asked);
    expect(sent).toContain('plan.pdf');
    for (const secret of ['Ada', 'diary', 'a.pdf']) expect(sent).not.toContain(secret);
    store.clearedHistory.value++;
    await vi.advanceTimersByTimeAsync(500);
    expect(bridge.asked.at(-1)).toEqual({ act: 'forget' });
    store.tabs.push({ id: 'n', kind: 'tool', tool: 'split', title: 'later.pdf', files: [file('later.pdf')] });
    await nextTick();
    await vi.advanceTimersByTimeAsync(500);
    expect(kept()).toMatchObject({ tabs: [{ title: 'later.pdf' }] });
    // An undone clearing names its own tabs again, and not the ones from before an earlier one.
    bridge.earlier = [earlier('before.pdf', null, file('before.pdf'))];
    store.leaveTabsOut();
    expect(store.earlierTabs.value).toEqual([]);
    await store.listTabsAgain();
    expect(store.earlierTabs.value.map((t) => t.title)).toEqual(['before.pdf']);
    expect(bridge.asked.slice(-3)).toMatchObject([{ act: 'forget' }, { act: 'list' }, { act: 'keep' }]);
    expect(kept()).toMatchObject({ tabs: [{ title: 'later.pdf' }] });
    store.settings.keepRecents = false;
    const count = bridge.asked.length;
    store.closeTab('n');
    await nextTick();
    await vi.advanceTimersByTimeAsync(500);
    expect(bridge.asked).toHaveLength(count);
  } finally {
    store.settings.keepRecents = true;
    vi.useRealTimers();
  }
});

it('tells the open notebook that its folder changed', () => {
  const heard = vi.fn();
  window.addEventListener('notebook-changed', heard, { once: true });
  bridge.emit({ type: 'notebookChanged' });
  expect(heard).toHaveBeenCalledOnce();
  expect(store.settings).not.toHaveProperty('type');
});
