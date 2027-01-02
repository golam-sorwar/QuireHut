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

const MODES = ['Edit', 'Comment', 'Fill & Sign', 'Organise pages', 'Redact', 'Read'] as const;
const QUICK = ['Compress', 'Merge', 'Split', 'Convert'];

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
  localStorage.clear();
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

  it('keeps the four shortcuts ahead of the labelled modes and moves between them by keyboard', async () => {
    const { w, tab, close } = mountEditor();
    try {
      const strip = w.get('.strip[role="toolbar"][aria-label="PDF tools"]');
      const buttons = strip.findAll('.tool');
      expect(buttons.slice(0, 3).map((b) => b.attributes('aria-label'))).toEqual(['Show pages and bookmarks', 'Undo', 'Redo']);
      const labelled = buttons.slice(3, 3 + QUICK.length + MODES.length);
      expect(labelled.map((b) => b.text())).toEqual([...QUICK, ...MODES]);
      expect(labelled.map((b) => b.attributes('aria-label'))).toEqual([...QUICK, ...MODES]);
      expect(labelled.every((b) => b.get('svg').attributes('width') === '18')).toBe(true);
      const edit = strip.get('[aria-label="Edit"]');
      expect(strip.get('[aria-label="Read"]').attributes('aria-pressed')).toBe('true');
      await strip.get('[aria-label="Convert"]').trigger('keydown', { key: 'ArrowRight' });
      expect(document.activeElement).toBe(edit.element);
      await edit.trigger('click');
      await flushPromises();
      expect(tab.mode).toBe('edit');
      expect(edit.attributes('aria-pressed')).toBe('true');
      expect(strip.get('[aria-label="Add"]').text()).toBe('Add');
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

  it('opens the current draft from each menu and keeps password changes separate from removing a password', async () => {
    const { w, tab, close } = mountEditor();
    try {
      expect(w.find('.strip [aria-label="Add a PDF password"]').exists()).toBe(false);
      const contents = {
        File: ['Title and details', 'Print', 'Repair PDF'],
        Edit: ['Undo', 'Redo', 'Edit text or pictures', 'Add text or pictures', 'Watermark'],
        Pages: ['Merge', 'Split', 'Organise pages', 'Page numbering'],
        Forms: ['Fill & Sign', 'Create form fields', 'Sign with a certificate'],
        'Scan & read': ['Read and search', 'Find in document', 'Recognise text'],
        'Review & protect': ['Check document', 'Password', 'Clean before sharing'],
        Export: ['Compress', 'Convert'],
      };
      expect(w.findAll('[data-title]').map((b) => b.text())).toEqual(Object.keys(contents));
      for (const [title, names] of Object.entries(contents)) {
        await w.get(`[data-title="${title}"]`).trigger('click');
        await flushPromises();
        const actions = w.findAll('.functions button');
        expect(actions.map((b) => b.attributes('aria-label'))).toEqual(expect.arrayContaining(names));
        expect(actions.every((b) => b.find('svg').exists())).toBe(true);
        expect(w.findAll('.functions')).toHaveLength(1);
      }
      await w.get('[data-title="Review & protect"]').trigger('click');
      await w.get('.functions [aria-label="Password"]').trigger('click');
      const choices = w.findAll('.functions .menu-list .menu-list button');
      expect(choices.map((b) => b.text())).toEqual(['Add', 'Remove']);
      await choices[0]!.trigger('click');
      await flushPromises();
      expect(w.find('.functions').exists()).toBe(false);
      expect(tab.task?.tool).toBe('protect');
      expect(tab.task?.files[0]?.handle).toBe(tab.session.session);
      expect(tabs).toHaveLength(2);
    } finally {
      close();
    }
  });

  it('folds the secondary modes in a narrow row and returns focus to the open menu title on Escape', async () => {
    const room = vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(760);
    const width = vi.spyOn(HTMLElement.prototype, 'offsetWidth', 'get').mockReturnValue(100);
    const { w, tab, close } = mountEditor();
    try {
      await nextTick();
      const strip = w.get('.strip');
      const more = strip.get('[aria-label="Show all tools"]');
      expect(more.attributes('aria-expanded')).toBe('false');
      for (const name of QUICK) expect(strip.get(`[aria-label="${name}"]`).isVisible()).toBe(true);
      expect(strip.get('[aria-label="Redact"]').isVisible()).toBe(false);
      await more.trigger('click');
      expect(more.attributes('aria-expanded')).toBe('true');
      for (const name of MODES) {
        const mode = strip.get(`[aria-label="${name}"]`);
        expect(mode.isVisible()).toBe(true);
        expect(mode.text()).toBe(name);
      }
      const trigger = w.get('[data-title="Forms"]');
      await trigger.trigger('keydown', { key: 'ArrowDown' });
      await flushPromises();
      expect(trigger.attributes('aria-expanded')).toBe('true');
      const items = w.findAll('.functions button');
      expect(document.activeElement).toBe(items[0]!.element);
      await items[0]!.trigger('keydown', { key: 'ArrowDown' });
      expect(document.activeElement).toBe(items[1]!.element);
      await items[1]!.trigger('keydown', { key: 'End' });
      expect(document.activeElement).toBe(items.at(-1)!.element);
      await items.at(-1)!.trigger('keydown', { key: 'Escape' });
      expect(w.find('.functions').exists()).toBe(false);
      expect(document.activeElement).toBe(trigger.element);
      await trigger.trigger('click');
      await w.get('.functions [aria-label="Fill & Sign"]').trigger('click');
      await flushPromises();
      expect(tab.mode).toBe('form');
      expect(strip.get('[aria-label="Fill & Sign"]').attributes('aria-pressed')).toBe('true');
      expect(w.find('.functions').exists()).toBe(false);
      await strip.get('[aria-label="Redact"]').trigger('click');
      await flushPromises();
      expect(tab.mode).toBe('redact');
      const redact = strip.get('[aria-label="Redact"]');
      expect(redact.attributes('aria-pressed')).toBe('true');
      expect(redact.classes()).toContain('redact');
      await trigger.trigger('click');
      await w.get('[data-title="Export"]').trigger('click');
      expect(trigger.attributes('aria-expanded')).toBe('false');
      expect(w.get('.functions').attributes('aria-label')).toBe('Export');
    } finally {
      close();
      room.mockRestore();
      width.mockRestore();
    }
  });
});
