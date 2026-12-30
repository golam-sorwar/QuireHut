import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const bridge = vi.hoisted(() => ({
  reply: {} as Record<string, (a: never) => unknown>,
  globalKey: vi.fn(),
  globalInfo: vi.fn(),
}));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string, args: never) => Promise.resolve(bridge.reply[name]?.(args) ?? null),
  windowDo: () => Promise.resolve(),
  windowStays: () => Promise.resolve(true),
  listen: () => Promise.resolve(),
  globalKey: bridge.globalKey,
  globalShortcutInfo: bridge.globalInfo,
}));

import { languages } from '@/lib/languages';
import { batchPane, capabilities, settings, showRunning } from '@/lib/store';
import { enabled } from '@/components/devtools/api/dispatch';
import BatchView from '@/views/BatchView.vue';
import SettingsView from '@/views/SettingsView.vue';

beforeEach(() => {
  bridge.globalKey.mockReset().mockResolvedValue(true);
  bridge.globalInfo.mockReset().mockResolvedValue({ mode: 'ready', message: '', platform: 'macos' });
  batchPane.value = 'setup';
  capabilities.value = {
    pdf: true,
    office: true,
    ocrLanguages: ['eng'],
    heic: true,
    background: true,
    archiveCheck: true,
    components: [],
    encoders: [],
    version: '0.4.0',
    platform: 'test',
  };
  bridge.reply.cacheBytes = () => 0;
  bridge.reply.scratch = () => null;
  bridge.reply.languages = () => ({ engine: '5', licence: '', models: [], installed: [] });
  bridge.reply.recipes = () => ({ recipes: [], damaged: [] });
  bridge.reply.watches = () => [];
  bridge.reply.queueOrder = () => [];
  bridge.reply.addedFonts = () => [];
  bridge.reply.components = () => ({ known: [], installed: [] });
});
afterEach(() => {
  capabilities.value = null;
  languages.value = null;
  batchPane.value = 'setup';
});

describe('Settings', () => {
  it('shows current connection choices without changing them or exposing a destination', async () => {
    const checks = settings.checkUpdates;
    const w = mount(SettingsView);
    try {
      settings.checkUpdates = false;
      await w
        .findAll('[role=tab]')
        .find((b) => b.text() === 'Privacy')!
        .trigger('click');
      const panel = w.get('[aria-label="Network and privacy"]');
      expect(panel.text()).toContain('This computer only');
      expect(panel.text()).toContain('Check manually');
      enabled.value = true;
      settings.checkUpdates = true;
      await flushPromises();
      expect(panel.text()).toContain('Other servers allowed');
      expect(panel.text()).toContain('Automatic checks');
      expect(panel.text()).not.toContain('https://');
    } finally {
      w.unmount();
      enabled.value = false;
      settings.checkUpdates = checks;
    }
  });

  it('uses everyday words and keeps language files out of the way', async () => {
    const w = mount(SettingsView);
    await flushPromises();
    const text = w.text();
    expect(text).toContain('Follows this computer');
    expect(text).toContain('Your name on comments');
    expect(text).not.toContain('Tesseract');
    expect(text).not.toContain('LibreOffice');
    expect(text).not.toContain('helper');
    const recognition = w.findAll('button[role="tab"]').find((b) => b.text() === 'Text recognition');
    expect(recognition).toBeTruthy();
    await recognition!.trigger('click');
    expect(w.text()).toContain('Languages to read');
    expect(w.find('input[aria-label="Search languages"]').exists()).toBe(false);
    await w.get('button[aria-expanded="false"]').trigger('click');
    expect(w.find('input[aria-label="Search languages"]').exists()).toBe(true);
    expect(w.text()).not.toContain('traineddata');
    expect(w.text()).not.toContain('Tesseract');
  });

  it('does not offer system utility files as languages to read', async () => {
    const listed = {
      engine: '5',
      licence: '',
      models: [
        {
          id: 'eng',
          kind: 'language' as const,
          name: 'English',
          native: 'English',
          script: 'Latin',
          tags: ['en'],
          rtl: false,
          vertical: false,
          files: [{ tier: 'fast' as const, bytes: 1, sha256: '', neural: true, older: true }],
        },
        {
          id: 'snum',
          kind: 'language' as const,
          name: 'snum',
          native: '',
          script: '',
          tags: [],
          rtl: false,
          vertical: false,
          files: [],
        },
      ],
      installed: [
        { id: 'eng', tier: 'fast' as const, bytes: 1, version: '', ours: false, neural: true, older: false, problem: '' },
        { id: 'snum', tier: 'own' as const, bytes: 1, version: '', ours: false, neural: false, older: true, problem: '' },
      ],
    };
    bridge.reply.languages = () => listed;
    languages.value = listed;
    const w = mount(SettingsView);
    await flushPromises();
    await w
      .findAll('button[role="tab"]')
      .find((b) => b.text() === 'Text recognition')!
      .trigger('click');
    expect(w.text()).toContain('English');
    expect(w.text()).not.toContain('snum');
  });

  it('says everything is ready without naming engines', async () => {
    const w = mount(SettingsView);
    await flushPromises();
    const extras = w.findAll('button[role="tab"]').find((b) => b.text() === 'Extras');
    await extras!.trigger('click');
    expect(w.text()).toContain('Everything needed is ready');
    expect(w.text()).not.toContain('veraPDF');
    expect(w.text()).not.toContain('Tesseract');
  });

  it('describes Manage Features with honest modular scope copy', async () => {
    const w = mount(SettingsView);
    await flushPromises();
    const tab = w.findAll('button[role="tab"]').find((b) => b.text() === 'Manage Features');
    expect(tab).toBeTruthy();
    await tab!.trigger('click');
    await flushPromises();
    expect(w.text()).toContain('Enable or disable built-in optional features');
    expect(w.text()).toContain('offline Browser guide');
    w.unmount();
  });
});

describe('Batch', () => {
  it('keeps a new batch and work that is running in one place', async () => {
    const w = mount(BatchView);
    await flushPromises();
    expect(w.text()).toContain('Set up');
    expect(w.text()).toContain('What’s running');
    expect(w.text()).not.toContain('Nothing is running');
    showRunning();
    await flushPromises();
    expect(w.text()).toContain('Nothing is running');
    expect(w.find('[role="region"][aria-label="What’s running"]').exists()).toBe(true);
  });
});

describe('Shortcuts from other programs', () => {
  it('shows every global action with its suggested key in the Shortcuts section', async () => {
    const w = mount(SettingsView);
    await flushPromises();
    await w
      .findAll('button[role="tab"]')
      .find((b) => b.text() === 'Shortcuts')!
      .trigger('click');
    const section = w.get('[data-testid="global-shortcuts"]');
    for (const label of [
      'Quick note from any program',
      'Capture an area from any program',
      'Capture a window from any program',
      'Capture a screen from any program',
      'Start or stop recording from any program',
      'Capture text from any program',
      'Capture the same area again',
    ]) {
      expect(section.text()).toContain(label);
    }
    expect(section.text()).toContain('Suggested:');
    expect(w.find('[data-testid="print-screen-choice"]').exists()).toBe(false);
  });

  it('offers Print Screen as a separate choice on Windows and says Windows may already use it', async () => {
    bridge.globalInfo.mockResolvedValue({ mode: 'ready', message: '', platform: 'windows' });
    const w = mount(SettingsView);
    await flushPromises();
    await w
      .findAll('button[role="tab"]')
      .find((b) => b.text() === 'Shortcuts')!
      .trigger('click');
    const choice = w.get('[data-testid="print-screen-choice"]');
    expect(choice.text()).toContain('Use Print Screen for a screen capture');
    expect(choice.text()).toContain('Windows may already use this key');
  });

  it('changes one key, keeps the others, and keeps the old key when another program has the new one', async () => {
    const before = { ...settings.shortcuts };
    try {
      settings.shortcuts['quick-note'] = 'Mod+Alt+N';
      settings.shortcuts['global-capture-area'] = 'Mod+Shift+Alt+1';
      const w = mount(SettingsView);
      await flushPromises();
      await w
        .findAll('button[role="tab"]')
        .find((b) => b.text() === 'Shortcuts')!
        .trigger('click');
      const press = (key: string) =>
        new KeyboardEvent('keydown', { key, ctrlKey: true, metaKey: true, shiftKey: true, altKey: true });
      const area = w.get('button[aria-label="Change shortcut for Capture an area from any program"]');
      await area.trigger('click');
      bridge.globalKey.mockResolvedValueOnce(false);
      await area.trigger('keydown', press('7'));
      await flushPromises();
      expect(bridge.globalKey).toHaveBeenCalledWith('global-capture-area', 'Mod+Alt+Shift+7');
      expect(bridge.globalKey).toHaveBeenCalledWith('global-capture-area', 'Mod+Shift+Alt+1');
      expect(settings.shortcuts['global-capture-area']).toBe('Mod+Shift+Alt+1');
      expect(settings.shortcuts['quick-note']).toBe('Mod+Alt+N');

      const quick = w.get('button[aria-label="Change shortcut for Quick note from any program"]');
      await quick.trigger('click');
      bridge.globalKey.mockResolvedValueOnce(true);
      await quick.trigger('keydown', press('M'));
      await flushPromises();
      expect(settings.shortcuts['quick-note']).toBe('Mod+Alt+Shift+M');
      expect(settings.shortcuts['global-capture-area']).toBe('Mod+Shift+Alt+1');
    } finally {
      settings.shortcuts = before;
    }
  });
});
