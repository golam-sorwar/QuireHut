import { mount } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';
import FirstVisit from '@/capture/ui/FirstVisit.vue';
import {
  FIRST_VISIT_STORAGE_KEY,
  PERMISSION_NOTES,
  detectCaptureOs,
  formatShortcutForOs,
  markFirstVisitDone,
  shouldShowFirstVisit,
  suggestedCaptureShortcuts,
  type CaptureOs,
  type StorageLike,
} from '@/capture/ui/firstVisit';

function memoryStorage(initial: Record<string, string> = {}): StorageLike & { data: Map<string, string> } {
  const data = new Map(Object.entries(initial));
  return {
    data,
    getItem(key) {
      return data.get(key) ?? null;
    },
    setItem(key, value) {
      data.set(key, value);
    },
  };
}

function throwingStorage(): StorageLike {
  return {
    getItem() {
      throw new Error('storage blocked');
    },
    setItem() {
      throw new Error('storage full');
    },
  };
}

describe('first-visit storage state', () => {
  it('shows only once until marked done', () => {
    const storage = memoryStorage();
    expect(shouldShowFirstVisit(storage)).toBe(true);

    markFirstVisitDone(storage);
    expect(storage.data.get(FIRST_VISIT_STORAGE_KEY)).toBe('1');
    expect(shouldShowFirstVisit(storage)).toBe(false);
    expect(shouldShowFirstVisit(storage)).toBe(false);
  });

  it('handles missing and throwing storage safely without throwing', () => {
    expect(shouldShowFirstVisit(null)).toBe(false);
    expect(() => markFirstVisitDone(null)).not.toThrow();

    const broken = throwingStorage();
    expect(shouldShowFirstVisit(broken)).toBe(false);
    expect(() => markFirstVisitDone(broken)).not.toThrow();
  });

  it('provides concise calm permission notes for every OS', () => {
    const osList: CaptureOs[] = ['macos', 'windows', 'linux', 'other'];
    for (const os of osList) {
      expect(PERMISSION_NOTES[os]).toBeTruthy();
      expect(PERMISSION_NOTES[os].length).toBeGreaterThan(20);
      expect(PERMISSION_NOTES[os].length).toBeLessThan(220);
    }
    expect(PERMISSION_NOTES.macos).toContain('Screen Recording');
    expect(PERMISSION_NOTES.windows).toContain('Windows');
    expect(PERMISSION_NOTES.linux).toContain('Wayland');
  });

  it('detects OS names and formats suggested shortcuts for macOS and other systems', () => {
    expect(detectCaptureOs('MacIntel')).toBe('macos');
    expect(detectCaptureOs('Win32')).toBe('windows');
    expect(detectCaptureOs('Linux x86_64')).toBe('linux');
    expect(detectCaptureOs('Unknown')).toBe('other');

    expect(formatShortcutForOs('Mod+Shift+Alt+1', 'macos')).toBe('⌘⇧⌥1');
    expect(formatShortcutForOs('Mod+Shift+Alt+1', 'windows')).toBe('Ctrl+Shift+Alt+1');
    expect(suggestedCaptureShortcuts('macos').map((item) => item.keys)).toContain('⌘⇧⌥1');
    expect(suggestedCaptureShortcuts('linux').map((item) => item.keys)).toContain('Ctrl+Shift+Alt+4');
  });
});

describe('FirstVisit component', () => {
  it('renders an accessible region with what Capture does, OS permission note and shortcuts', () => {
    const storage = memoryStorage();
    const wrapper = mount(FirstVisit, {
      props: { os: 'macos', storage },
    });

    const region = wrapper.get('[role="region"]');
    const headingId = region.attributes('aria-labelledby');
    expect(headingId).toBeTruthy();
    const heading = wrapper.get(`#${headingId}`);
    expect(heading.text()).toBe('Welcome to Capture');

    expect(wrapper.text()).toContain('Take screenshots, record your screen and pull text from pictures.');
    expect(wrapper.get('[data-testid="permission-note"]').text()).toContain(PERMISSION_NOTES.macos);
    expect(wrapper.get('[data-testid="suggested-shortcuts"]').text()).toContain('⌘⇧⌥1');

    const buttons = wrapper.findAll('button');
    expect(buttons.map((b) => b.text())).toEqual(['Turn on', 'Not now']);
    expect(buttons.every((b) => b.attributes('type') === 'button')).toBe(true);
  });

  it('can hide the permission note when not needed', () => {
    const storage = memoryStorage();
    const wrapper = mount(FirstVisit, {
      props: { os: 'windows', storage, showPermissionNote: false },
    });

    expect(wrapper.find('[data-testid="permission-note"]').exists()).toBe(false);
    expect(wrapper.get('[data-testid="suggested-shortcuts"]').text()).toContain('Ctrl+Shift+Alt+1');
  });

  it('marks done, hides and never returns after clicking Turn on', async () => {
    const storage = memoryStorage();
    const wrapper = mount(FirstVisit, {
      props: { os: 'windows', storage },
    });

    await wrapper
      .findAll('button')
      .find((b) => b.text() === 'Turn on')!
      .trigger('click');

    expect(wrapper.emitted('turn-on')).toHaveLength(1);
    expect(wrapper.emitted('dismiss')).toBeUndefined();
    expect(storage.data.get(FIRST_VISIT_STORAGE_KEY)).toBe('1');
    expect(wrapper.find('[role="region"]').exists()).toBe(false);

    const again = mount(FirstVisit, {
      props: { os: 'windows', storage },
    });
    expect(again.find('[role="region"]').exists()).toBe(false);
  });

  it('marks done, hides and never returns after clicking Not now', async () => {
    const storage = memoryStorage();
    const wrapper = mount(FirstVisit, {
      props: { os: 'linux', storage },
    });

    await wrapper
      .findAll('button')
      .find((b) => b.text() === 'Not now')!
      .trigger('click');

    expect(wrapper.emitted('dismiss')).toHaveLength(1);
    expect(wrapper.emitted('turn-on')).toBeUndefined();
    expect(storage.data.get(FIRST_VISIT_STORAGE_KEY)).toBe('1');
    expect(wrapper.find('[role="region"]').exists()).toBe(false);

    const again = mount(FirstVisit, {
      props: { os: 'linux', storage },
    });
    expect(again.find('[role="region"]').exists()).toBe(false);
  });

  it('dismisses with Escape and marks first visit done', async () => {
    const storage = memoryStorage();
    const wrapper = mount(FirstVisit, {
      props: { os: 'other', storage },
    });

    await wrapper.get('[role="region"]').trigger('keydown', { key: 'Escape' });

    expect(wrapper.emitted('dismiss')).toHaveLength(1);
    expect(storage.data.get(FIRST_VISIT_STORAGE_KEY)).toBe('1');
    expect(wrapper.find('[role="region"]').exists()).toBe(false);
  });

  it('stays quiet without crashing when storage throws', () => {
    const wrapper = mount(FirstVisit, {
      props: { os: 'macos', storage: throwingStorage() },
    });

    expect(wrapper.find('[role="region"]').exists()).toBe(false);
  });

  it('shows the matching OS permission note for each platform', () => {
    const osList: CaptureOs[] = ['macos', 'windows', 'linux', 'other'];
    for (const os of osList) {
      const wrapper = mount(FirstVisit, {
        props: { os, storage: memoryStorage() },
      });
      expect(wrapper.get('[data-testid="permission-note"]').text()).toContain(PERMISSION_NOTES[os]);
      wrapper.unmount();
    }
  });
});
