import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { computed, ref } from 'vue';
import type { FilePlaces } from '@/bindings/FilePlaces';
import type { ReadingPlace } from '@/bindings/ReadingPlace';
import ReadingPlaces from '@/editor/ReadingPlaces.vue';
import SettingsView from '@/views/SettingsView.vue';
import { editorKey } from '@/lib/editor';
import { settings } from '@/lib/store';

const byHandle = new Map<string, ReadingPlace[]>();
const calls: { name: string; args?: Record<string, unknown> }[] = [];

vi.mock('@/lib/bridge', () => ({
  native: false,
  call: vi.fn(async (name: string, args?: Record<string, unknown>) => {
    calls.push({ name, args });
    if (name === 'filePlaces') {
      const handle = String(args?.handle ?? '');
      return {
        id: `ref-${handle}`,
        status: 'found',
        places: [...(byHandle.get(handle) ?? [])],
        lastPage: null,
      } satisfies FilePlaces;
    }
    if (name === 'savePlaces') {
      const handle = String(args?.handle ?? '');
      const places = (args?.places as ReadingPlace[]) ?? [];
      byHandle.set(handle, [...places]);
      return {
        id: `ref-${handle}`,
        status: 'found',
        places: [...places],
        lastPage: null,
      } satisfies FilePlaces;
    }
    if (name === 'clearPlaces') {
      byHandle.clear();
      return null;
    }
    if (name === 'cacheBytes') return 0;
    if (name === 'scratch') return { name: '', missing: false, free: 1024 };
    if (name === 'languages') return { engine: true, installed: ['eng'], added: [], missing: [] };
    if (name === 'components') return { models: [], added: [] };
    if (name === 'addedFonts') return [];
    if (name === 'setSettings') return null;
    if (name === 'history') return [];
    return null;
  }),
  draw: vi.fn(),
  listen: vi.fn(),
  windowDo: vi.fn(),
  windowStays: vi.fn(async () => false),
  asError: (e: unknown) => ({ code: 'internal', detail: String(e) }),
}));

function mountPlaces(handle: string, name = 'contract.pdf', pageCount = 6) {
  const current = ref(1);
  const goTo = vi.fn();
  const ed = {
    tab: { file: { handle, name } },
    current,
    info: computed(() => ({
      pages: Array.from({ length: pageCount }, (_, i) => ({ label: String(i + 1) })),
    })),
    goTo,
  };
  const wrapper = mount(ReadingPlaces, {
    global: { provide: { [editorKey as symbol]: ed } },
  });
  return { wrapper, current, goTo };
}

describe('private reading places', () => {
  beforeEach(() => {
    byHandle.clear();
    calls.length = 0;
    localStorage.clear();
    settings.keepRecents = true;
  });

  it('keeps two files with the same name completely separate and never writes to localStorage', async () => {
    const a = mountPlaces('handle-a', 'contract.pdf');
    await flushPromises();

    await a.wrapper.find('input').setValue('Confidential clause');
    await a.wrapper.find('form').trigger('submit');
    await flushPromises();

    expect(a.wrapper.text()).toContain('Confidential clause');
    expect(localStorage.getItem('quirehut.reader:contract.pdf')).toBeNull();
    a.wrapper.unmount();

    const b = mountPlaces('handle-b', 'contract.pdf');
    await flushPromises();
    expect(b.wrapper.text()).not.toContain('Confidential clause');
    expect(b.wrapper.text()).toContain('0 places');
    b.wrapper.unmount();
  });

  it('shows old localStorage notes once with Keep and Delete buttons', async () => {
    localStorage.setItem('quirehut.reader:contract.pdf', JSON.stringify([{ page: 2, note: 'Old note' }]));

    const first = mountPlaces('handle-a', 'contract.pdf');
    await flushPromises();
    expect(first.wrapper.text()).toContain('These notes may belong to another file with the same name.');
    expect(first.wrapper.text()).toContain('Old note');

    const keepBtn = first.wrapper.findAll('button').find((b) => b.text() === 'Keep');
    expect(keepBtn).toBeDefined();
    await keepBtn!.trigger('click');
    await flushPromises();

    expect(localStorage.getItem('quirehut.reader:contract.pdf')).toBeNull();
    expect(byHandle.get('handle-a')).toEqual([{ page: 2, note: 'Old note' }]);
    first.wrapper.unmount();

    // Delete discards old notes without saving them.
    localStorage.setItem('quirehut.reader:other.pdf', JSON.stringify([{ page: 0, note: 'Wrong file' }]));
    const second = mountPlaces('handle-b', 'other.pdf');
    await flushPromises();
    const deleteBtn = second.wrapper.findAll('button').find((b) => b.text() === 'Delete');
    expect(deleteBtn).toBeDefined();
    await deleteBtn!.trigger('click');
    await flushPromises();

    expect(localStorage.getItem('quirehut.reader:other.pdf')).toBeNull();
    expect(byHandle.get('handle-b')).toBeUndefined();
    second.wrapper.unmount();
  });

  it('preserves the whole set of earlier notes if a same-named PDF is too short', async () => {
    const key = 'quirehut.reader:contract.pdf';
    const raw = JSON.stringify([
      { page: 0, note: 'Opening' },
      { page: 4, note: 'Ending' },
    ]);
    localStorage.setItem(key, raw);
    const short = mountPlaces('short', 'contract.pdf', 2);
    const long = mountPlaces('long', 'contract.pdf', 6);
    await flushPromises();
    expect(short.wrapper.get('.legacy .primary').attributes('disabled')).toBeDefined();
    expect(localStorage.getItem(key)).toBe(raw);
    await long.wrapper.get('.legacy .primary').trigger('click');
    await flushPromises();
    expect(byHandle.get('long')).toEqual(JSON.parse(raw));
    expect(short.wrapper.find('.legacy').exists()).toBe(false);
    expect(byHandle.has('short')).toBe(false);
    short.wrapper.unmount();
    long.wrapper.unmount();
  });

  it('stores nothing when history is turned off', async () => {
    settings.keepRecents = false;
    const view = mountPlaces('handle-secret', 'secret.pdf');
    await flushPromises();

    await view.wrapper.find('input').setValue('Do not save');
    await view.wrapper.find('form').trigger('submit');
    await flushPromises();

    expect(calls.some((c) => c.name === 'savePlaces')).toBe(false);
    expect(localStorage.length).toBe(0);
    view.wrapper.unmount();
  });

  it('offers Clear private notes in Settings Privacy and clears broker and legacy storage', async () => {
    byHandle.set('handle-a', [{ page: 0, note: 'Saved' }]);
    localStorage.setItem('quirehut.reader:old.pdf', JSON.stringify([{ page: 0, note: 'Legacy' }]));

    const reader = mountPlaces('handle-a');
    await flushPromises();
    expect(reader.wrapper.text()).toContain('Saved');
    const w = mount(SettingsView);
    await flushPromises();
    const privacyTab = w.findAll('button[role="tab"]').find((b) => b.text().includes('Privacy'));
    expect(privacyTab).toBeDefined();
    await privacyTab!.trigger('click');
    await flushPromises();

    const clearBtn = w.findAll('button').find((b) => b.text().trim() === 'Clear private notes');
    expect(clearBtn).toBeDefined();
    await clearBtn!.trigger('click');
    await flushPromises();

    expect(calls.some((c) => c.name === 'clearPlaces')).toBe(true);
    expect(byHandle.size).toBe(0);
    expect(reader.wrapper.text()).not.toContain('Saved');
    reader.wrapper.unmount();
    expect(localStorage.getItem('quirehut.reader:old.pdf')).toBeNull();
    w.unmount();
  });
});
