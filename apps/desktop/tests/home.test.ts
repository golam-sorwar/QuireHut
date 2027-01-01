import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';

const bridge = vi.hoisted(() => ({ reply: {} as Record<string, (a: never) => unknown>, calls: [] as [string, unknown][] }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string, args: never) => {
    bridge.calls.push([name, args]);
    return Promise.resolve(bridge.reply[name]?.(args) ?? null);
  },
  windowDo: () => Promise.resolve(),
  windowStays: () => Promise.resolve(true),
  listen: () => Promise.resolve(),
}));

import { features } from '@/lib/features';
import { settingsAt } from '@/lib/components';
import * as store from '@/lib/store';
import { settings } from '@/lib/store';
import HomeView from '@/views/HomeView.vue';
import MarkdownStudio from '@/views/MarkdownStudio.vue';
import ToolsView from '@/views/ToolsView.vue';

beforeEach(() => {
  store.tabs.splice(1);
  store.activeId.value = 'home';
  bridge.calls.length = 0;
  store.history.value = [];
  settings.favourites = ['edit-pdf', 'merge', 'compress-pdf', 'resize-image', 'compress-image', 'convert'];
  bridge.reply.history = () => [];
});

describe('Home', () => {
  it('puts studios first without repeating favourites or showing history when it is off', async () => {
    settings.keepRecents = false;
    settings.favourites = ['data-studio', 'browser', 'merge'];
    const w = mount(HomeView);
    try {
      await flushPromises();
      const names = w.findAll('.card strong').map((el) => el.text());
      expect(names.slice(0, 5)).toEqual([
        'PDF Studio',
        'Document Studio',
        'Spreadsheet Studio',
        'Developer Tools',
        'Notes & Reminders',
      ]);
      expect(names.filter((name) => name === 'Spreadsheet Studio')).toHaveLength(1);
      expect(names).not.toContain('Browser');
      expect(w.text()).not.toContain('Recent files');
      expect(bridge.calls.some(([name]) => name === 'history')).toBe(false);
    } finally {
      settings.keepRecents = true;
      w.unmount();
    }
  });

  it('shows the configured palette shortcut and lets the keyboard reach and leave results', async () => {
    settings.shortcuts.palette = 'Mod+Shift+P';
    const w = mount(HomeView, { attachTo: document.body });
    try {
      await flushPromises();
      const launch = w.findAll('button').find((b) => b.text().includes('Ctrl+Shift+P'))!;
      await launch.trigger('click');
      expect(store.palette.value).toBe(true);
      store.palette.value = false;
      const input = w.get('input[type=search]');
      await input.setValue('mail merge');
      expect(w.get('#home-results').text()).toContain('Letters from a list');
      await input.trigger('keydown', { key: 'ArrowDown' });
      const first = w.get('#home-results .card');
      expect(document.activeElement).toBe(first.element);
      await first.trigger('keydown', { key: 'Escape' });
      expect(document.activeElement).toBe(input.element);
      expect(w.find('#home-results').exists()).toBe(false);
      await input.setValue('keyboard shortcuts');
      await input.trigger('keydown', { key: 'Enter' });
      expect(store.activeId.value).toBe('settings');
      expect(settingsAt.value).toBe('Shortcuts');
    } finally {
      delete settings.shortcuts.palette;
      settingsAt.value = '';
      store.palette.value = false;
      w.unmount();
    }
  });

  it('does not force Browser onto Home unless the user pinned it as a favourite', async () => {
    features.value = {
      browser: 'ready',
      writing: 'setup',
      guide: 'ready',
      guideBytes: 42,
      guideSourceBytes: 42,
      guideText: 'guide',
      version: '1.2.0',
    };
    try {
      const unpinned = mount(HomeView);
      await flushPromises();
      expect(unpinned.findAll('button.card').some((c) => c.text().includes('Browser'))).toBe(false);
      unpinned.unmount();

      settings.favourites = [...settings.favourites, 'browser'];
      const pinned = mount(HomeView);
      await flushPromises();
      expect(pinned.findAll('button.card').some((c) => c.text().includes('Browser'))).toBe(true);
      pinned.unmount();
    } finally {
      features.value = undefined;
    }
  });
  it('shows a restored review without a misleading zero change count', () => {
    const name = 'Comparison of left and right (no decisions)';
    store.leftovers.value = [{ id: 'run/review', name, changes: 0, when: 1000 }];
    const w = mount(HomeView);
    try {
      expect(w.text()).toContain(name);
      expect(w.text()).not.toContain('0 changes');
    } finally {
      w.unmount();
      store.leftovers.value = [];
    }
  });
  it.each(['Scanned page 001.png', 'Untitled'])('warns before discarding the only copy of %s', async (name) => {
    store.leftovers.value = [{ id: 'run/one', name, changes: 0, when: 1000 }];
    const w = mount(HomeView);
    try {
      const kept = w.get('[aria-labelledby="kept"]');
      expect(kept.text()).not.toMatch(/original/i);
      expect(kept.get(`[aria-label="Open ${name} with its changes"]`).text()).toContain('Open');
      await kept.get(`[aria-label="Discard unsaved work in ${name}"]`).trigger('click');
      const dialog = w.get('[role=dialog]');
      expect(dialog.text()).toContain(name);
      expect(dialog.text()).toContain('only copy');
      expect(dialog.text()).toContain('cannot be undone');
      expect(dialog.text()).not.toMatch(/original/i);
      expect(dialog.get('[autofocus]').text()).toBe('Keep');
    } finally {
      w.unmount();
      store.leftovers.value = [];
    }
  });
  it('shows everyday tools beside favourites, without repeating one', async () => {
    const w = mount(HomeView);
    await flushPromises();
    const text = w.text();
    for (const name of [
      'Edit PDF text or pictures',
      'Compress PDF',
      'Merge PDFs',
      'Split PDF',
      'Organise pages',
      'PDF to Word',
      'PDF to Excel',
      'Compare PDFs',
    ])
      expect(text, name).toContain(name);
    const cards = w.findAll('button.card');
    expect(cards.filter((c) => c.text().includes('Edit PDF text or pictures'))).toHaveLength(1);
    expect(cards.filter((c) => c.text().includes('Compare PDFs'))).toHaveLength(1);
  });

  it('searches tools on the page and opens the first match with Enter', async () => {
    const w = mount(HomeView);
    await flushPromises();
    const input = w.get('input[type="search"]');
    await input.setValue('PDF to Word');
    await nextTick();
    expect(w.find('#home-results').text()).toContain('PDF to Word');
    expect(w.find('#fav').exists()).toBe(false);
    await input.trigger('keydown', { key: 'Enter' });
    expect(store.tabs.at(-1)).toMatchObject({ kind: 'tool', tool: 'pdf-to-word' });
    expect((input.element as HTMLInputElement).value).toBe('');
  });

  it('turns a typed request into steps, and says when nothing matches', async () => {
    const w = mount(HomeView);
    await flushPromises();
    const input = w.get('input[type="search"]');
    await input.setValue('compress below 2 MB');
    await nextTick();
    expect(w.find('#home-results').text()).toContain('Compress below 2 MB');
    await input.trigger('keydown', { key: 'Enter' });
    expect(store.tabs.at(-1)).toMatchObject({
      kind: 'tool',
      tool: 'command',
      values: { text: 'compress below 2 MB', option: 0 },
    });

    const second = mount(HomeView);
    await flushPromises();
    const box = second.get('input[type="search"]');
    await box.setValue('zzzz');
    await nextTick();
    expect(second.find('#home-results').text()).toContain('No tool matches');
    await second
      .get('#home-results')
      .findAll('button')
      .find((b) => b.text() === 'Clear')!
      .trigger('click');
    expect(second.find('#fav').exists()).toBe(true);
    expect(second.text()).toContain('Split PDF');
  });

  it('links directly from All tools to Settings → Manage Features', async () => {
    const w = mount(ToolsView);
    const manageBtn = w.findAll('button').find((b) => b.text().trim() === 'Manage Features');
    expect(manageBtn).toBeTruthy();
    await manageBtn!.trigger('click');
    await nextTick();
    expect(store.activeId.value).toBe('settings');
    expect(settingsAt.value).toBe('Manage Features');
    settingsAt.value = '';
    w.unmount();
  });

  it('adds and removes a favourite from the All tools card without opening the tool', async () => {
    const w = mount(ToolsView);
    const star = w.get('button[aria-label="Split PDF is a favourite"]');
    expect(star.attributes('aria-pressed')).toBe('false');
    await star.trigger('click');
    await nextTick();
    expect(settings.favourites).toContain('split');
    expect(store.tabs).toHaveLength(1);
    await w.get('button[aria-label="Split PDF is a favourite"]').trigger('click');
    await nextTick();
    expect(settings.favourites).not.toContain('split');
  });

  it('shows the latest five Markdown documents and removes one', async () => {
    store.history.value = Array.from({ length: 7 }, (_, i) => ({
      id: `m${i}`,
      name: `note${i}.md`,
      folder: 'Docs',
      at: i,
      what: 'opened' as const,
      file: { handle: `h${i}`, name: `note${i}.md`, bytes: 10, revision: '1', info: null, error: null },
    }));
    bridge.reply.history = () => store.history.value;
    bridge.reply.forgetHistory = ({ id }: { id: string }) => {
      store.history.value = store.history.value.filter((h) => h.id !== id);
      return null;
    };
    const w = mount(MarkdownStudio, { props: { id: 'md', files: [] } });
    await flushPromises();
    expect(w.findAll('.recent-list li')).toHaveLength(5);
    await w.get('button[aria-label="Remove note0.md from recent documents"]').trigger('click');
    await flushPromises();
    expect(bridge.calls.filter(([name]) => name === 'forgetHistory')).toEqual([['forgetHistory', { id: 'm0' }]]);
    expect(store.history.value.some((h) => h.id === 'm0')).toBe(false);
  });

  it('removes one file from recent files without opening it', async () => {
    bridge.reply.history = () => [
      {
        id: 'one',
        name: 'notes.md',
        folder: 'Work',
        at: 1,
        what: 'opened',
        file: { handle: 'h1', name: 'notes.md', bytes: 120, revision: '1', info: null, error: null },
      },
    ];
    const w = mount(HomeView);
    await flushPromises();
    await w.get('button[aria-label="Remove notes.md from recent files"]').trigger('click');
    await flushPromises();
    expect(bridge.calls.filter(([name]) => name === 'forgetHistory')).toEqual([['forgetHistory', { id: 'one' }]]);
    expect(store.tabs).toHaveLength(1);
  });
});

it('opens files directly and protects recovered changes until discard is confirmed', async () => {
  store.leftovers.value = [{ id: 'one', name: 'First.pdf', changes: 2, when: 1000 }];
  bridge.reply.pickFiles = () => [];
  const w = mount(HomeView);
  try {
    await w
      .findAll('button')
      .find((b) => b.text().includes('Open files'))!
      .trigger('click');
    expect(bridge.calls).toContainEqual(['pickFiles', { many: true, kinds: [] }]);
    const remove = () => w.get('[aria-label="Discard unsaved work in First.pdf"]').trigger('click');
    await remove();
    await w.get('[autofocus]').trigger('click');
    expect(bridge.calls.some(([name]) => name === 'forgetUnsaved')).toBe(false);
    await remove();
    await w.get('[role=dialog] .danger').trigger('click');
    await flushPromises();
    expect(bridge.calls).toContainEqual(['forgetUnsaved', { id: 'one' }]);
    expect(store.leftovers.value).toEqual([]);
  } finally {
    w.unmount();
    store.leftovers.value = [];
  }
});
