import { mount, flushPromises } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { featureError, features, featureReady, type FeatureStatus } from '@/lib/features';
import { findAnything, catalogue } from '@/lib/search';
import { homeTools, toolById } from '@/lib/tools';
import { closeTab, openTool, tabs } from '@/lib/store';
import ManageFeatures from '@/components/ManageFeatures.vue';
import { featureRequest, openBrowser } from '@/lib/bridge';

vi.mock('@/lib/bridge', async (get) => ({
  ...(await get<typeof import('@/lib/bridge')>()),
  native: true,
  featureRequest: vi.fn(),
  openBrowser: vi.fn(async () => {}),
}));

const initial: FeatureStatus = {
  browser: 'ready',
  writing: 'setup',
  guide: 'ready',
  guideBytes: 42,
  guideSourceBytes: 42,
  guideText: 'Manage your bookmarks',
  version: '1.2.0',
};
afterEach(() => {
  for (const tab of [...tabs]) if (tab.kind === 'tool') closeTab(tab.id, true);
  features.value = undefined;
  featureError.value = '';
  vi.clearAllMocks();
});

describe('optional workspaces', () => {
  it('distinguishes an eligible trial from an unavailable build before and after enabling', async () => {
    features.value = { ...initial, browser: 'disabled' };
    const view = mount(ManageFeatures);
    const card = view.get('article');
    expect(card.get('.state').text()).toBe('Off');
    expect(card.text()).not.toContain('Unavailable');
    vi.mocked(featureRequest).mockResolvedValueOnce(initial);
    await card.get('[aria-label="Enable Browser"]').trigger('click');
    await flushPromises();
    expect(card.get('.state').text()).toBe('Enabled');
    expect(card.find('[aria-label="Open Browser"]').exists()).toBe(true);
    expect(openBrowser).not.toHaveBeenCalled();
    view.unmount();
  });

  it('explains a restricted build without offering to enable Browser or blocking offline writing', async () => {
    features.value = { ...initial, browser: 'unavailable', writing: 'ready' };
    const view = mount(ManageFeatures);
    const card = view.get('article');
    expect(card.text()).toContain('Unavailable');
    expect(card.text()).toContain('saved Browser data');
    expect(card.find('button').exists()).toBe(false);
    expect(view.text()).not.toContain('Ollama');
    expect(view.text()).toContain('source view');
    expect(featureReady('writing-assistant')).toBe(true);
    openTool('browser');
    expect(openBrowser).not.toHaveBeenCalled();
    expect(toolById('browser')).toBeUndefined();
    view.unmount();
  });

  it('only exposes locally enabled tools, including stale favourites and repeated searches', () => {
    for (const enabled of [false, true, false]) {
      features.value = enabled ? { ...initial, writing: 'ready' } : { ...initial, browser: 'disabled', writing: 'disabled' };
      for (const id of ['browser', 'writing-assistant']) {
        const listed = enabled && id === 'browser';
        expect(featureReady(id)).toBe(enabled);
        expect(!!toolById(id)).toBe(listed);
        expect(homeTools([id]).chosen.length).toBe(Number(listed));
        for (const word of [id.replace('-', ' '), id + 'z', '']) {
          const rows = catalogue(word).tools;
          if (word === id + 'z' && listed) continue;
          expect(rows.some((t) => t.id === id)).toBe(listed);
        }
      }
    }
    expect(findAnything('manage features').rows[0]).toMatchObject({ place: 'features' });
  });
  it('launches only by explicit action and forwards neither file nor query', () => {
    features.value = initial;
    findAnything('browser');
    expect(openBrowser).not.toHaveBeenCalled();
    openTool('browser', [], { url: 'https://example.org' });
    expect(openBrowser).toHaveBeenCalledExactlyOnceWith();
    expect(tabs.some((t) => t.kind === 'tool' && t.tool === 'browser')).toBe(false);
    features.value = { ...initial, browser: 'disabled' };
    openTool('browser');
    expect(openBrowser).toHaveBeenCalledTimes(1);
  });
  it('enables writing in context without adding a launcher and asks before removing the guide', async () => {
    features.value = initial;
    openTool('writing-assistant');
    const view = mount(ManageFeatures, { global: { stubs: { ModalDialog: { template: '<div role="dialog"><slot/></div>' } } } });
    const press = async (label: string) => {
      await view
        .findAll('button')
        .find((b) => b.text() === label)!
        .trigger('click');
      await flushPromises();
    };
    expect(tabs.some((t) => t.kind === 'tool' && t.tool === 'writing-assistant')).toBe(false);
    vi.mocked(featureRequest).mockResolvedValueOnce({ ...initial, writing: 'ready' });
    await press('Enable Writing Assistant');
    expect(featureRequest).toHaveBeenCalledWith('writing-assistant', 'enable');
    openTool('writing-assistant');
    expect(featureReady('writing-assistant')).toBe(true);
    expect(view.find('[aria-label="Open Writing Assistant"]').exists()).toBe(false);
    expect(view.text()).toContain('Ollama');
    expect(view.text()).toContain('Browser guide');
    expect(view.text()).toContain('Open websites in tabs');
    expect(view.text()).toContain('offers your default browser');
    const tool = toolById('browser')!;
    expect([view.text(), tool.summary, tool.aliases].join(' ')).not.toMatch(
      /practice notes|demo|sample|admin|student|test sessions/i,
    );
    expect(tabs.some((t) => t.kind === 'tool' && t.tool === 'writing-assistant')).toBe(false);
    await view.get('[aria-label="Disable Writing Assistant"]').trigger('click');
    expect(view.get('[role="dialog"]').text()).toContain('Markdown Studio');
    await press('Cancel');
    expect(featureReady('writing-assistant')).toBe(true);
    await press('Remove…');
    expect(view.get('[role="dialog"]').text()).toContain('42 bytes');
    await press('Cancel');
    expect(featureRequest).toHaveBeenCalledTimes(1);
    view.unmount();
  });
  it('offers a confirmed Reset feature settings recovery when feature settings are damaged', async () => {
    features.value = undefined;
    featureError.value = 'Feature settings are damaged and could not be read. Reset feature settings to restore defaults.';
    const view = mount(ManageFeatures, { global: { stubs: { ModalDialog: { template: '<div role="dialog"><slot/></div>' } } } });
    const press = async (label: string) => {
      await view
        .findAll('button')
        .find((b) => b.text().trim() === label)!
        .trigger('click');
      await flushPromises();
    };
    expect(view.text()).toContain('Reset feature settings…');
    await press('Reset feature settings…');
    expect(view.get('[role="dialog"]').text()).toContain('Restore default feature settings');
    await press('Cancel');
    expect(featureRequest).not.toHaveBeenCalled();

    vi.mocked(featureRequest).mockResolvedValueOnce(initial);
    await press('Reset feature settings…');
    await press('Reset feature settings');
    expect(featureRequest).toHaveBeenCalledWith(undefined, 'reset');
    expect(features.value).toEqual(initial);
    expect(featureError.value).toBe('');
    view.unmount();
  });
});
