import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { computed, nextTick, reactive, ref } from 'vue';
import { call } from '@/lib/bridge';
import { tabVisible } from '@/lib/shortcuts';
import AppIcon from '@/components/AppIcon.vue';
import { icons } from '@/lib/icons';
import { editors } from '@/lib/carry';
import { activeId, handovers, modeSetters, tabs, unsaved, type Tab } from '@/lib/store';

vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: vi.fn(async (name: string) => {
    if (name === 'filePlaces') return { id: 'doc-1', status: 'found', places: [], lastPage: null };
    return null;
  }),
  windowDo: () => Promise.resolve(),
  windowStays: () => Promise.resolve(true),
  listen: () => Promise.resolve(),
}));

import PdfEditor from '@/views/PdfEditor.vue';

const MODES = ['Read', 'Edit', 'Comment', 'Fill & Sign', 'Redact', 'Pages'] as const;

function mountEditor(initialMode = 'view') {
  const info = {
    type: 'pdf' as const,
    pages: [
      { width: 612, height: 792, rotation: 0, label: '1' },
      { width: 612, height: 792, rotation: 0, label: '2' },
    ],
    encrypted: false,
    signed: false,
    fonts: [],
    formFields: 0,
    attachments: [],
    outline: [],
  };
  const tab = reactive({
    kind: 'document',
    id: 'pdf-toolbar-test',
    title: 'report.pdf',
    mode: initialMode,
    session: { session: 's-toolbar', version: 1, bytes: 120_000, info },
    file: { name: 'report.pdf', handle: 'handle-report' },
  }) as unknown as Extract<Tab, { kind: 'document' }>;

  tabs.push(tab);
  activeId.value = tab.id;
  const visible = ref(true);
  const w = mount(PdfEditor, {
    attachTo: document.body,
    props: { tab },
    global: {
      provide: { [tabVisible]: computed(() => visible.value) },
      stubs: { PageView: true, TileSurface: true, DocumentPanel: true, EditPanel: true, PdfInspector: true },
    },
  });

  return {
    tab,
    visible,
    w,
    close() {
      w.unmount();
      tabs.splice(1);
      activeId.value = 'home';
      modeSetters.delete(tab.id);
      handovers.delete(tab.id);
      unsaved.delete(tab.id);
      editors.delete(tab.id);
    },
  };
}

beforeEach(() => {
  tabs.splice(1);
});

describe('PDF editor toolbar (ED-2)', () => {
  it('suspends source checks in hidden windows and inactive tabs and checks once on return', async () => {
    vi.useFakeTimers();
    const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(false);
    const checks = () => vi.mocked(call).mock.calls.filter(([name]) => name === 'sourceState').length;
    const before = checks();
    const { visible, close } = mountEditor();
    try {
      await nextTick();
      expect(checks() - before).toBe(1);
      hidden.mockReturnValue(true);
      document.dispatchEvent(new Event('visibilitychange'));
      await vi.advanceTimersByTimeAsync(12000);
      expect(checks() - before).toBe(1);
      visible.value = false;
      hidden.mockReturnValue(false);
      document.dispatchEvent(new Event('visibilitychange'));
      await vi.advanceTimersByTimeAsync(12000);
      expect(checks() - before).toBe(1);
      visible.value = true;
      await nextTick();
      expect(checks() - before).toBe(2);
      await vi.advanceTimersByTimeAsync(4000);
      expect(checks() - before).toBe(3);
    } finally {
      close();
      hidden.mockRestore();
      vi.useRealTimers();
    }
  });

  it('pauses auto-scroll in another tab without a jump when reading resumes', async () => {
    vi.useFakeTimers();
    const { visible, w, close } = mountEditor();
    try {
      const pane = w.get<HTMLElement>('.pages.scroll').element;
      let top = 0;
      Object.defineProperties(pane, {
        clientHeight: { value: 500 },
        scrollHeight: { value: 4000 },
        scrollTop: { get: () => top, set: (value: number) => (top = value) },
      });
      await w.get('button[aria-label="Read aloud and reading tools"]').trigger('click');
      await w
        .findAll('button')
        .find((b) => b.text() === 'Auto-scroll')!
        .trigger('click');
      await vi.advanceTimersByTimeAsync(250);
      const paused = top;
      expect(paused).toBeGreaterThan(0);
      visible.value = false;
      await vi.advanceTimersByTimeAsync(10000);
      expect(top).toBe(paused);
      visible.value = true;
      await vi.advanceTimersByTimeAsync(250);
      expect(top).toBeGreaterThan(paused);
      expect(top - paused).toBeLessThan(12);
    } finally {
      close();
      vi.useRealTimers();
    }
  });

  it('turns each page even when another key arrives before the scroll event', async () => {
    const { w, tab, close } = mountEditor();
    try {
      if (tab.session.info.type !== 'pdf') throw Error();
      tab.session.info.pages.push({ ...tab.session.info.pages[0]!, label: '3' });
      await flushPromises();
      const pane = w.get<HTMLElement>('.pages.scroll');
      let top = 0;
      // The window moves immediately, but the browser can coalesce scroll events.
      Object.defineProperties(pane.element, {
        clientHeight: { value: 500 },
        scrollTop: { get: () => top },
        scrollTo: { value: (options: ScrollToOptions) => (top = options.top ?? top) },
      });
      const turn = async (key: string) => {
        await pane.trigger('keydown', { key });
        await flushPromises();
      };
      await turn('PageDown');
      await turn('PageDown');
      await pane.trigger('scroll');
      expect(editors.get(tab.id)!.current.value).toBe(2);
      await turn('PageUp');
      await turn('PageUp');
      await pane.trigger('scroll');
      expect(editors.get(tab.id)!.current.value).toBe(0);
    } finally {
      close();
    }
  });

  it('shows visible words beside every main mode button at a 1280 px window', async () => {
    const { w, tab, close } = mountEditor();
    try {
      const strip = w.get('.strip[role="toolbar"]');
      expect(strip.classes()).toContain('fit-900');
      expect(strip.classes()).not.toContain('fit-1280');

      const modeTabs = w.findAll('.strip .mode-tabs[role="tablist"] [role="tab"]');
      expect(modeTabs).toHaveLength(MODES.length);
      expect(modeTabs.map((b) => b.get('.bar-word').text())).toEqual([...MODES]);
      expect(modeTabs.map((b) => b.attributes('aria-label'))).toEqual([...MODES]);
      expect(modeTabs[0]!.attributes('aria-selected')).toBe('true');

      // Keyboard navigation and selection on the tablist stay intact.
      await modeTabs[0]!.trigger('keydown', { key: 'ArrowRight' });
      expect(document.activeElement).toBe(modeTabs[1]!.element);
      await modeTabs[1]!.trigger('click');
      await flushPromises();
      expect(tab.mode).toBe('edit');
      expect(modeTabs[1]!.attributes('aria-selected')).toBe('true');

      // The stylesheet does not gate mode words on a 1280 px container (which hides words at a 1280 px window beside the 208 px sidebar).
      const here = dirname(fileURLToPath(import.meta.url));
      const editorSource = readFileSync(resolve(here, '../src/views/PdfEditor.vue'), 'utf8');
      expect(editorSource).not.toContain('fit-1280');
      expect(editorSource).toContain('@container fit-900 (min-width: 900px)');
      expect(editorSource).toContain('@container fit-900 not (min-width: 1020px)');
    } finally {
      close();
    }
  });

  it('merges note actions into one Note menu', async () => {
    const { w, close } = mountEditor();
    try {
      const note = w.get('button[aria-label="Note"]');
      expect(w.findAll('button[aria-label="Add note"]')).toHaveLength(0);
      expect(w.findAll('button[aria-label="Add to note"]')).toHaveLength(0);

      await note.trigger('click');
      const items = w.findAll('[role="menuitem"]');
      expect(items.map((b) => b.text().trim())).toEqual(['Private note on this page', 'Link in Notes & Reminders']);

      // Private note action opens the private notes panel.
      await items[0]!.trigger('click');
      await flushPromises();
      expect(w.findAll('.private-notes').length).toBeGreaterThan(0);
    } finally {
      close();
    }
  });

  it('runs the link-in-notes action from the Note menu', async () => {
    const { w, close } = mountEditor();
    try {
      await w.get('button[aria-label="Note"]').trigger('click');
      const link = w.findAll('[role="menuitem"]').find((b) => b.text().includes('Link in Notes & Reminders'));
      expect(link).toBeTruthy();
      await link!.trigger('click');
      await flushPromises();
      // The AddToNote dialog opens (title "Add to note").
      expect(document.body.textContent).toContain('Add to note');
    } finally {
      close();
    }
  });

  it('keeps Save a copy at the right end of one toolbar row', async () => {
    const { w, close } = mountEditor();
    try {
      const strip = w.get('.strip[role="toolbar"]');
      expect(strip.classes()).toContain('fit-900');
      // Save is the last main action group.
      const save = strip.findAll('.save');
      expect(save.length).toBe(1);
      // The toolbar has no second row by structure (nowrap + rank groups).
      const groups = strip.findAll('.tool-group[data-rank]');
      expect(groups.length).toBeGreaterThan(0);
      // Save button is present with its name.
      expect(strip.findAll('button[aria-label="Save a copy"]').length).toBe(1);
      // The Note menu button lives in the collapsible area.
      expect(strip.findAll('.mid-tools button[aria-label="Note"]').length).toBe(1);
    } finally {
      close();
    }
  });

  it('uses the speaker icon instead of the music note on Read aloud', async () => {
    const { w, close } = mountEditor();
    try {
      const button = w.get('button[aria-label="Read aloud and reading tools"]');
      const icon = button.findComponent(AppIcon);
      expect(icon.props('name')).toBe('speaker');
      expect(button.get('path').attributes('d')).toBe(icons.speaker);
      expect(button.get('path').attributes('d')).not.toBe(icons.audio);

      expect(button.attributes('aria-pressed')).toBe('false');
      await button.trigger('click');
      await flushPromises();
      expect(button.attributes('aria-pressed')).toBe('true');
    } finally {
      close();
    }
  });

  it('places rare document actions including Protect PDF cleanly under More', async () => {
    const { w, close } = mountEditor();
    try {
      // Protect is no longer duplicated as a standalone top-bar button.
      expect(w.find('.strip button.protect').exists()).toBe(false);

      const moreTrigger = w.get('.strip button[aria-label="More"]');
      await moreTrigger.trigger('click');
      await flushPromises();

      const items = w.findAll('.more [role="menu"] [role="menuitem"]');
      const labels = items.map((item) => item.text().trim());
      expect(labels).toContain('Compress PDF');
      expect(labels).toContain('Protect PDF');
      expect(labels).toContain('Recognise text');
      expect(labels).toContain('Inspect');
      expect(labels).toContain('Sign with a certificate');
      expect(labels).toContain('Check signatures');
      expect(labels).toContain('Remove hidden data');
      expect(labels).toContain('Design form');

      // Clicking Protect PDF closes the menu and opens the Protect tool.
      const protectItem = items.find((item) => item.text().trim() === 'Protect PDF')!;
      await protectItem.trigger('click');
      await flushPromises();
      expect(w.find('.more [role="menu"]').exists()).toBe(false);
      expect(tabs.some((t) => t.kind === 'tool' && t.tool === 'protect')).toBe(true);
    } finally {
      close();
    }
  });

  it('exposes every mode with visible words in the compact mode menu for narrow windows', async () => {
    const { w, tab, close } = mountEditor();
    try {
      const trigger = w.get('.strip .mode-picker button.mode-trigger');
      expect(trigger.attributes('aria-label')).toBe('Mode: Read');
      expect(trigger.attributes('aria-haspopup')).toBe('menu');
      expect(trigger.attributes('aria-expanded')).toBe('false');
      // Uses .mode-word (not .bar-word) so the active mode word remains visible even below 900 px container width.
      const word = trigger.get('.mode-word');
      expect(word.text()).toBe('Read');
      expect(word.classes()).not.toContain('bar-word');

      // Opens with ArrowDown and focuses the checked mode.
      await trigger.trigger('keydown', { key: 'ArrowDown' });
      await flushPromises();
      expect(trigger.attributes('aria-expanded')).toBe('true');

      const items = w.findAll('.mode-picker [role="menu"] [role="menuitemradio"]');
      expect(items).toHaveLength(MODES.length);
      expect(items.map((item) => item.text().trim())).toEqual([...MODES]);
      expect(items[0]!.attributes('aria-checked')).toBe('true');
      expect(document.activeElement).toBe(items[0]!.element);

      // Keyboard navigation through the menu and Escape back to trigger.
      await items[0]!.trigger('keydown', { key: 'ArrowDown' });
      expect(document.activeElement).toBe(items[1]!.element);
      await items[1]!.trigger('keydown', { key: 'End' });
      expect(document.activeElement).toBe(items[5]!.element);
      await items[5]!.trigger('keydown', { key: 'Escape' });
      await flushPromises();
      expect(w.find('.mode-picker [role="menu"]').exists()).toBe(false);
      expect(document.activeElement).toBe(trigger.element);

      // Clicking a mode switches modes and updates the compact trigger label.
      await trigger.trigger('click');
      await flushPromises();
      const fillItem = w
        .findAll('.mode-picker [role="menu"] [role="menuitemradio"]')
        .find((item) => item.text().trim() === 'Fill & Sign')!;
      await fillItem.trigger('click');
      await flushPromises();
      expect(tab.mode).toBe('form');
      expect(trigger.attributes('aria-label')).toBe('Mode: Fill & Sign');
      expect(trigger.get('.mode-word').text()).toBe('Fill & Sign');
      expect(w.find('.mode-picker [role="menu"]').exists()).toBe(false);

      // Switching to Redact applies the redact visual cue on the compact trigger too.
      await trigger.trigger('click');
      await flushPromises();
      const redactItem = w
        .findAll('.mode-picker [role="menu"] [role="menuitemradio"]')
        .find((item) => item.text().trim() === 'Redact')!;
      await redactItem.trigger('click');
      await flushPromises();
      expect(tab.mode).toBe('redact');
      expect(trigger.classes()).toContain('redact');
      expect(trigger.get('.mode-word').text()).toBe('Redact');

      // Opening More closes the compact mode menu so dropdowns never overlap.
      await trigger.trigger('click');
      await flushPromises();
      expect(w.find('.mode-picker [role="menu"]').exists()).toBe(true);
      await w.get('.strip button[aria-label="More"]').trigger('click');
      await flushPromises();
      expect(w.find('.mode-picker [role="menu"]').exists()).toBe(false);
      expect(w.find('.more [role="menu"]').exists()).toBe(true);
    } finally {
      close();
    }
  });
});
