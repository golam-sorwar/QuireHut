import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const call = vi.hoisted(() => vi.fn(async (_name: string, _args?: unknown): Promise<unknown> => null));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call,
  windowDo: () => Promise.resolve(),
  windowStays: () => Promise.resolve(true),
  listen: () => Promise.resolve(),
}));

import CommandPalette from '@/components/CommandPalette.vue';
import { settingsAt } from '@/lib/components';
import * as store from '@/lib/store';
import { registerStudioProvider, searchStudios, studioProviderIds, type StudioEntry } from '@/lib/studioSearch';

const palette = () =>
  mount(CommandPalette, { attachTo: document.body, global: { stubs: { ModalDialog: { template: '<div><slot /></div>' } } } });

const names = (box: ReturnType<typeof palette>) => box.findAll('[role="option"] strong').map((s) => s.text());

async function type(box: ReturnType<typeof palette>, query: string) {
  await box.get('input').setValue(query);
  await flushPromises();
  await flushPromises();
}

beforeEach(() => {
  store.tabs.splice(1);
  store.activeId.value = 'home';
  call.mockReset().mockImplementation(async (name) => (name === 'history' ? [] : null));
});

describe('local results in the Command Palette', () => {
  afterEach(() => {
    vi.useRealTimers();
    store.settings.keepRecents = true;
    store.history.value = [];
    store.actions.clear();
    settingsAt.value = '';
  });

  it('offers studios and only actions of the current tab before typing', async () => {
    store.openTool('notes');
    const run = vi.fn();
    store.actions.set('home', [{ label: 'Other action', icon: 'home', run }]);
    store.actions.set(store.activeId.value, [{ label: 'My action', icon: 'doc', run }]);
    const box = palette();
    try {
      expect(names(box)).toEqual(
        expect.arrayContaining(['My action', 'Document Studio', 'Spreadsheet Studio', 'Developer Tools', 'Notes & Reminders']),
      );
      expect(names(box)).not.toContain('Other action');
      expect(names(box)).not.toContain('Browser');
      expect(box.text()).toContain('Ctrl+K');
      expect(box.text()).toMatch(/link/i);
      await box.get('input').trigger('keydown', { key: 'Enter', isComposing: true });
      expect(run).not.toHaveBeenCalled();
      await box.get('input').trigger('keydown', { key: 'Enter' });
      expect(run).toHaveBeenCalledOnce();
    } finally {
      box.unmount();
    }
  });

  it.each([
    ['word', 'Document Studio', 'document-studio'],
    ['mail merge', 'Document Studio', 'document-studio'],
    ['spreadsheet', 'Spreadsheet Studio', 'data-studio'],
    ['compare files', 'Spreadsheet Studio', 'data-studio'],
    ['tasks', 'Notes & Reminders', 'notes'],
    ['postman', 'API Studio', 'developer-tools', 'api'],
    ['JSON', 'JSON Studio', 'developer-tools', 'structured'],
  ])('opens the local destination for %s on Enter', async (query, name, tool, utility?: string) => {
    const box = palette();
    try {
      await type(box, query);
      expect(names(box)[0]).toBe(name);
      expect(names(box).filter((n) => n === name)).toHaveLength(1);
      await box.get('input').trigger('keydown', { key: 'Enter' });
      expect(store.active.value).toMatchObject({ tool, ...(utility ? { values: { utility } } : {}) });
      expect(call).not.toHaveBeenCalled();
    } finally {
      box.unmount();
    }
  });

  it('opens the Shortcuts section, not the first page of Settings', async () => {
    const box = palette();
    try {
      await type(box, 'shortcuts');
      expect(names(box)[0]).toBe('Keyboard shortcuts');
      await box.get('input').trigger('keydown', { key: 'Enter' });
      expect(store.activeId.value).toBe('settings');
      expect(settingsAt.value).toBe('Shortcuts');
    } finally {
      box.unmount();
    }
  });

  it('shows only available recent files, honours disabled history, and opens by handle', async () => {
    const file = { handle: 'sheet', revision: '1', name: 'Lab prices.xlsx', info: null, error: null, bytes: 10 };
    const item = { id: '1', name: file.name, folder: 'Work', at: 123, what: 'opened' as const, file };
    store.history.value = [{ ...item, id: '2', name: 'Lost prices.xlsx', file: null }, item];
    const box = palette();
    try {
      expect(names(box)).toContain(file.name);
      await type(box, 'PRICES');
      expect(names(box)).toEqual([file.name]);
      store.settings.keepRecents = false;
      await flushPromises();
      expect(names(box)).not.toContain(file.name);
      store.settings.keepRecents = true;
      await flushPromises();
      await box.get('input').trigger('keydown', { key: 'Enter' });
      await flushPromises();
      expect(store.active.value).toMatchObject({ tool: 'data-studio', files: [{ handle: 'sheet' }] });
    } finally {
      box.unmount();
    }
  });

  it('searches notes only by choice, ignores late answers and opens a live result without showing its text', async () => {
    vi.useFakeTimers();
    const box = palette();
    try {
      await box.get('input').setValue('first');
      await vi.advanceTimersByTimeAsync(500);
      expect(call).not.toHaveBeenCalled();
      let finish!: (value: unknown) => void;
      call.mockImplementationOnce(() => new Promise((resolve) => (finish = resolve)));
      await box.get('input[type=checkbox]').setValue(true);
      await vi.advanceTimersByTimeAsync(500);
      expect(call).toHaveBeenCalledWith('notebook', { ask: { act: 'search', query: 'first' } });
      call.mockResolvedValueOnce({
        notes: [{ id: 'n', title: 'Minutes', text: 'Private words' }],
        deleted: [{ id: 'd', title: 'Old' }],
      });
      await box.get('input').setValue('second');
      await vi.advanceTimersByTimeAsync(500);
      finish({ notes: [{ id: 'late', title: 'Late' }] });
      await vi.advanceTimersByTimeAsync(0);
      expect(names(box)).toContain('Minutes');
      expect(box.text()).not.toMatch(/Late|Old|Private words/);
      await box
        .findAll('[role=option]')
        .find((o) => o.text().includes('Minutes'))!
        .trigger('click');
      expect(store.active.value).toMatchObject({ tool: 'notes', values: { action: 'read', noteId: 'n' } });
    } finally {
      box.unmount();
    }
  });

  it('does not search an empty or cancelled note query and keeps tools available on a notebook error', async () => {
    vi.useFakeTimers();
    const box = palette();
    try {
      const toggle = box.get('input[type=checkbox]');
      await toggle.setValue(true);
      await vi.advanceTimersByTimeAsync(500);
      await box.get('input').setValue('word');
      await toggle.setValue(false);
      await vi.advanceTimersByTimeAsync(500);
      expect(call).not.toHaveBeenCalled();
      call.mockRejectedValueOnce(new Error('private error'));
      await toggle.setValue(true);
      await vi.advanceTimersByTimeAsync(500);
      expect(box.text()).toContain('Could not search notes');
      expect(box.text()).not.toContain('private error');
      expect(names(box)[0]).toBe('Document Studio');
    } finally {
      box.unmount();
    }
  });

  it('keeps the keyboard selection on the chosen tool when another studio arrives', async () => {
    let release!: (entries: StudioEntry[]) => void;
    const remove = registerStudioProvider({ id: 'waiting', load: () => new Promise((resolve) => (release = resolve)) });
    const box = palette();
    try {
      await type(box, 'word');
      const input = box.get('input');
      await input.trigger('keydown', { key: 'ArrowDown' });
      const selected = () => box.get('[aria-selected=true] strong').text();
      const choice = selected();
      release([{ id: 'delayed', name: 'Word index', summary: '', icon: 'doc', tool: 'files' }]);
      await flushPromises();
      expect(names(box)[1]).toBe('Word index');
      expect(selected()).toBe(choice);
      await type(box, 'tasks');
      expect(selected()).toBe('Notes & Reminders');
    } finally {
      remove();
      box.unmount();
    }
  });
});

describe('studio providers', () => {
  const cleanups: (() => void)[] = [];
  afterEach(() => {
    while (cleanups.length) cleanups.pop()!();
  });

  it('registers the studios that ship with the app', () => {
    expect(studioProviderIds()).toContain('studios');
  });

  it('loads a provider only when the palette first searches, and only once', async () => {
    const load = vi.fn(async (): Promise<StudioEntry[]> => [
      { id: 'lazy-one', name: 'Lazy Studio', summary: 'Loaded on demand', icon: 'doc', tool: 'files' },
    ]);
    cleanups.push(registerStudioProvider({ id: 'lazy', load }));
    expect(load).not.toHaveBeenCalled();
    expect(await searchStudios('   ')).toEqual([]);
    expect(load).not.toHaveBeenCalled();
    expect((await searchStudios('lazy studio')).map((s) => s.id)).toEqual(['lazy-one']);
    await searchStudios('lazy');
    expect(load).toHaveBeenCalledTimes(1);
  });

  it('matches every typed word against the start of a name or other word', async () => {
    expect((await searchStudios('json stu')).map((s) => s.name)).toEqual(['JSON Studio']);
    expect((await searchStudios('YAML')).map((s) => s.name)).toEqual(['JSON Studio']);
    expect((await searchStudios('smtp')).map((s) => s.name)).toEqual(['Email Sandbox']);
    expect(await searchStudios('json spreadsheet')).toEqual([]);
    expect(await searchStudios('nothing here')).toEqual([]);
  });

  it('lists a studio once when two providers offer it', async () => {
    const entry: StudioEntry = {
      id: 'json-studio',
      name: 'JSON Studio',
      summary: 'Again',
      icon: 'braces',
      tool: 'developer-tools',
    };
    cleanups.push(registerStudioProvider({ id: 'again', load: async () => [entry] }));
    expect((await searchStudios('json studio')).map((s) => s.id)).toEqual(['json-studio']);
  });

  it('stops waiting for a search that was cancelled, and never starts one already cancelled', async () => {
    let release!: (entries: StudioEntry[]) => void;
    const load = vi.fn(() => new Promise<StudioEntry[]>((resolve) => (release = resolve)));
    cleanups.push(registerStudioProvider({ id: 'slow', load }));
    const stop = new AbortController();
    const pending = searchStudios('slow studio', stop.signal);
    stop.abort();
    expect(await pending).toEqual([]);
    release([{ id: 'slow-one', name: 'Slow Studio', summary: '', icon: 'doc', tool: 'files' }]);
    const gone = new AbortController();
    gone.abort();
    expect(await searchStudios('json studio', gone.signal)).toEqual([]);
  });

  it('drops removed providers in flight and never sends searches to Browser', async () => {
    let finish!: (entries: StudioEntry[]) => void;
    const slow = new Promise<StudioEntry[]>((resolve) => (finish = resolve));
    const entry: StudioEntry = { id: 'closed', name: 'Closed Studio', summary: '', icon: 'doc', tool: 'files' };
    const remove = registerStudioProvider({ id: 'removed', load: () => slow });
    const pending = searchStudios('closed');
    await Promise.resolve();
    remove();
    finish([entry]);
    expect(await pending).toEqual([]);
    cleanups.push(
      registerStudioProvider({
        id: 'web',
        load: async () => [
          { ...entry, tool: 'browser' },
          { ...entry, tool: 'web-search' },
          { ...entry, tool: 'writing-assistant' },
        ],
      }),
    );
    expect(await searchStudios('closed')).toEqual([]);
  });

  it('releases pending searches even if a replaced provider never responds', async () => {
    const entry: StudioEntry = { id: 'later', name: 'Later', summary: '', icon: 'doc', tool: 'files' };
    const load = vi
      .fn<() => Promise<StudioEntry[]>>()
      .mockImplementationOnce(() => new Promise(() => {}))
      .mockResolvedValue([entry]);
    const provider = { id: 'replace', load };
    const removeOld = registerStudioProvider(provider);
    cleanups.push(removeOld);
    const pending = searchStudios('json studio');
    await Promise.resolve();
    cleanups.push(registerStudioProvider(provider));
    removeOld();
    expect((await searchStudios('later')).map((s) => s.id)).toEqual(['later']);
    expect((await pending).map((s) => s.id)).toEqual(['json-studio']);
  });

  it('lets other studios register and removes them again', async () => {
    const remove = registerStudioProvider({
      id: 'notes',
      load: async () => [{ id: 'notes', name: 'Notes & Reminders', summary: 'Notes', icon: 'checklist', tool: 'files' }],
    });
    expect((await searchStudios('reminders')).map((s) => s.name)).toEqual(['Notes & Reminders']);
    remove();
    expect(studioProviderIds()).not.toContain('notes');
    expect(await searchStudios('reminders')).toEqual([]);
  });

  it('keeps searching when a provider fails to load', async () => {
    cleanups.push(registerStudioProvider({ id: 'broken', load: () => Promise.reject(new Error('missing')) }));
    expect((await searchStudios('json studio')).map((s) => s.name)).toEqual(['JSON Studio']);
  });
});

describe('studios in the Command Palette', () => {
  it('offers JSON Studio by name and opens it in Developer Tools', async () => {
    const box = palette();
    await type(box, 'json studio');
    const options = box.findAll('[role="option"]');
    expect(names(box)[0]).toBe('Developer Tools');
    const at = names(box).indexOf('JSON Studio');
    expect(at).toBe(1);
    expect(options[at]!.text()).toContain('Format, validate');
    await options[at]!.trigger('click');
    expect(store.active.value).toMatchObject({ kind: 'tool', tool: 'developer-tools', values: { utility: 'structured' } });
    box.unmount();
  });

  it('finds JSON Studio and Email Sandbox from the word “studio” and from mail words', async () => {
    const box = palette();
    await type(box, 'studio');
    expect(names(box)).toContain('JSON Studio');
    expect(names(box).filter((n) => n === 'Spreadsheet Studio')).toHaveLength(1);
    expect(names(box).filter((n) => n === 'Markdown Studio')).toHaveLength(1);
    await type(box, 'mail catcher');
    expect(names(box)).toContain('Email Sandbox');
    box.unmount();
  });

  it('opens Email Sandbox on its own panel with the keyboard', async () => {
    const box = palette();
    const field = box.get('input[role="combobox"]');
    await type(box, 'email sandbox');
    const at = names(box).indexOf('Email Sandbox');
    expect(at).toBeGreaterThan(0);
    for (let i = 0; i < at; i++) await field.trigger('keydown', { key: 'ArrowDown' });
    expect(field.attributes('aria-activedescendant')).toBe('pal-' + at);
    const chosen = box.findAll('[role="option"]')[at]!;
    expect(chosen.attributes('aria-selected')).toBe('true');
    expect(chosen.attributes('role')).toBe('option');
    expect(box.get('#palette-list').attributes('role')).toBe('listbox');
    await field.trigger('keydown', { key: 'ArrowUp' });
    expect(field.attributes('aria-activedescendant')).toBe('pal-' + (at - 1));
    await field.trigger('keydown', { key: 'ArrowDown' });
    await field.trigger('keydown', { key: 'Enter' });
    expect(store.active.value).toMatchObject({ kind: 'tool', tool: 'developer-tools', values: { utility: 'email' } });
    box.unmount();
  });

  it('does not list a studio twice when its tool is already a result', async () => {
    const box = palette();
    await type(box, 'data studio');
    expect(names(box)).not.toContain('Data Studio');
    expect(names(box).filter((n) => n === 'Spreadsheet Studio')).toHaveLength(1);
    await type(box, 'markdown studio');
    expect(names(box).filter((n) => n === 'Markdown Studio')).toHaveLength(1);
    box.unmount();
  });

  it('shows no studio rows before anything is typed, and drops rows from an earlier query', async () => {
    const box = palette();
    await flushPromises();
    expect(names(box)).not.toContain('JSON Studio');
    await type(box, 'json studio');
    expect(names(box)).toContain('JSON Studio');
    await type(box, 'rotate pdf');
    expect(names(box)).not.toContain('JSON Studio');
    await type(box, '');
    expect(names(box)).not.toContain('JSON Studio');
    box.unmount();
  });

  it('keeps the palette on this computer: searching studios makes no request', async () => {
    const fetchSpy = vi.spyOn(globalThis, 'fetch');
    const box = palette();
    await type(box, 'json studio');
    await type(box, 'api studio');
    expect(names(box)).not.toContain('Email Sandbox');
    expect(fetchSpy).not.toHaveBeenCalled();
    fetchSpy.mockRestore();
    box.unmount();
  });
});
