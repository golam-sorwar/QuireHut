import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { computed, ref } from 'vue';
import type { FilePlaces } from '@/bindings/FilePlaces';
import type { ReadingPlace } from '@/bindings/ReadingPlace';
import ReadingPlaces from '@/editor/ReadingPlaces.vue';
import SettingsView from '@/views/SettingsView.vue';
import { call } from '@/lib/bridge';
import { editorKey } from '@/lib/editor';
import { notices, settings } from '@/lib/store';

const byHandle = new Map<string, ReadingPlace[]>();
const calls: { name: string; args?: Record<string, unknown> }[] = [];
// What the notes file is like. Locked and damaged ones refuse every other request.
let file: 'readable' | 'damaged' | 'locked' = 'readable';
const unavailable = { code: 'io', detail: 'saved notes are not available' };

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
    if (name === 'reviewPlaces') {
      if (file === 'locked') throw unavailable;
      if (file === 'damaged') return { notes: 0, files: 0, revision: 8, damaged: true };
      const sets = [...byHandle.values()].filter((places) => places.length);
      return { notes: sets.reduce((n, places) => n + places.length, 0), files: sets.length, revision: 7, damaged: false };
    }
    if (
      name === 'clearPlaces' ||
      (name === 'setSettings' && (args?.settings as { keepRecents: boolean }).keepRecents === false)
    ) {
      if (file === 'locked') throw unavailable;
      if ((args?.review as { damaged: boolean }).damaged !== (file === 'damaged')) throw { code: 'inputChanged' };
      file = 'readable';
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
  globalKey: vi.fn(async () => false),
  globalShortcutInfo: vi.fn(async () => ({ mode: 'local', message: '', platform: '' })),
  nativeCaptureCapabilities: vi.fn(async () => null),
  listen: vi.fn(),
  windowDo: vi.fn(),
  windowStays: vi.fn(async () => false),
  asError: (e: unknown) => (typeof e === 'object' && e && 'code' in e ? e : { code: 'invalidRequest', detail: String(e) }),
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

async function privacy() {
  const w = mount(SettingsView, { attachTo: document.body });
  await flushPromises();
  const privacyTab = w.findAll('button[role="tab"]').find((b) => b.text().includes('Privacy'));
  expect(privacyTab).toBeDefined();
  await privacyTab!.trigger('click');
  await flushPromises();
  const clearBtn = w.findAll('button').find((b) => b.text().trim() === 'Clear private notes');
  expect(clearBtn).toBeDefined();
  const history = w.get<HTMLButtonElement>('button[role="switch"]');
  return { w, clear: clearBtn!, history };
}

describe('private reading places', () => {
  beforeEach(() => {
    byHandle.clear();
    file = 'readable';
    calls.length = 0;
    notices.length = 0;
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
    const { w, clear } = await privacy();
    await clear.trigger('click');
    await flushPromises();
    await w.get('[role="dialog"]').trigger('keydown', { key: 'Escape' });
    await flushPromises();
    expect(w.find('[role="dialog"]').exists()).toBe(false);
    expect(byHandle.size).toBe(1);
    expect(localStorage.getItem('quirehut.reader:old.pdf')).not.toBeNull();

    await clear.trigger('click');
    await flushPromises();
    const dialog = w.get('[role="dialog"]');
    expect(dialog.text()).toContain('1 note in 1 file');
    expect(dialog.text()).toContain('1 earlier note saved under 1 file name');
    expect(dialog.text()).not.toContain('old.pdf');
    expect(document.activeElement?.textContent).toBe('Cancel');
    expect(calls.some((c) => c.name === 'clearPlaces')).toBe(false);
    expect(reader.wrapper.text()).toContain('Saved');
    expect(localStorage.getItem('quirehut.reader:old.pdf')).not.toBeNull();
    await dialog.get('.danger').trigger('click');
    await flushPromises();
    expect(calls.find((c) => c.name === 'clearPlaces')?.args).toEqual({
      review: { notes: 1, files: 1, revision: 7, damaged: false },
    });
    expect(calls.some((c) => c.name === 'clearPlaces')).toBe(true);
    expect(byHandle.size).toBe(0);
    expect(reader.wrapper.text()).not.toContain('Saved');
    reader.wrapper.unmount();
    expect(localStorage.getItem('quirehut.reader:old.pdf')).toBeNull();
    w.unmount();
  });

  it('keeps history and notes until turning history off is confirmed, even for marks without text', async () => {
    byHandle.set('handle-a', [
      { page: 1, note: 'First' },
      { page: 4, note: '' },
    ]);
    byHandle.set('handle-b', [{ page: 0, note: 'Second' }]);
    byHandle.set('position-only', []);
    const key = 'quirehut.reader:legacy.pdf';
    localStorage.setItem(key, JSON.stringify([{ page: 2, note: 'Earlier' }]));
    const { w, history } = await privacy();
    for (const cancel of ['Escape', 'Cancel']) {
      history.element.focus();
      await history.trigger('click');
      await flushPromises();
      const dialog = w.get('[role="dialog"]');
      expect(dialog.text()).toContain('Turn off file history?');
      expect(dialog.text()).toContain('3 notes in 2 files');
      expect(dialog.text()).toContain('spreadsheet views saved only on this computer');
      expect(document.activeElement?.textContent).toBe('Cancel');
      expect(history.attributes('aria-checked')).toBe('true');
      if (cancel === 'Escape') await dialog.trigger('keydown', { key: 'Escape' });
      else await dialog.get('[autofocus]').trigger('click');
      await flushPromises();
      expect(w.find('[role="dialog"]').exists()).toBe(false);
      expect(document.activeElement).toBe(history.element);
      expect(calls.some((c) => c.name === 'setSettings' || c.name === 'clearPlaces')).toBe(false);
      expect(localStorage.getItem(key)).not.toBeNull();
      expect(byHandle.size).toBe(3);
      expect(settings.keepRecents).toBe(true);
    }

    await history.trigger('click');
    await flushPromises();
    await w.get('[role="dialog"] .danger').trigger('click');
    await flushPromises();
    expect(calls.find((c) => c.name === 'setSettings')?.args).toMatchObject({
      settings: { keepRecents: false },
      review: { notes: 3, files: 2, revision: 7 },
    });
    expect(history.attributes('aria-checked')).toBe('false');
    expect(byHandle.size).toBe(0);
    expect(localStorage.getItem(key)).toBeNull();
    w.unmount();
  });

  it('skips confirmation when there are only reading positions and when enabling file history', async () => {
    byHandle.set('position-only', []);
    const { w, clear, history } = await privacy();
    // No question follows without notes, so the setting itself says what goes.
    expect(w.text()).toMatch(/Turning this off deletes the list[^.]*spreadsheet views saved only on this computer/);
    await clear.trigger('click');
    await flushPromises();
    expect(w.find('[role="dialog"]').exists()).toBe(false);
    expect(calls.some((c) => c.name === 'clearPlaces')).toBe(true);
    await history.trigger('click');
    await flushPromises();
    expect(w.find('[role="dialog"]').exists()).toBe(false);
    expect(settings.keepRecents).toBe(false);
    await history.trigger('click');
    await flushPromises();
    expect(settings.keepRecents).toBe(true);
    expect(calls.filter((c) => c.name === 'reviewPlaces')).toHaveLength(2);
    w.unmount();
  });

  it('asks about earlier notes alone and leaves any changed since the question intact', async () => {
    const key = 'quirehut.reader:legacy.pdf';
    localStorage.setItem(key, JSON.stringify([{ page: 0, note: '' }]));
    const { w, clear } = await privacy();
    await clear.trigger('click');
    await flushPromises();
    const dialog = w.get('[role="dialog"]');
    expect(dialog.text()).toContain('1 earlier note saved under 1 file name');
    const changed = JSON.stringify([{ page: 0, note: 'New text' }]);
    localStorage.setItem(key, changed);
    await dialog.get('.danger').trigger('click');
    await flushPromises();
    expect(calls.some((c) => c.name === 'clearPlaces')).toBe(false);
    expect(localStorage.getItem(key)).toBe(changed);
    expect(notices.at(-1)?.tone).toBe('error');
    w.unmount();
  });

  it('preserves earlier notes and history when the broker refuses an outdated review', async () => {
    const key = 'quirehut.reader:legacy.pdf';
    localStorage.setItem(key, JSON.stringify([{ page: 0, note: 'Earlier' }]));
    const { w, history } = await privacy();
    await history.trigger('click');
    await flushPromises();
    vi.mocked(call).mockRejectedValueOnce(new Error('Notes changed'));
    await w.get('[role="dialog"] .danger').trigger('click');
    await flushPromises();
    expect(settings.keepRecents).toBe(true);
    expect(localStorage.getItem(key)).not.toBeNull();
    expect(notices.at(-1)?.tone).toBe('error');
    w.unmount();
  });

  it('keeps saved notes when earlier notes cannot be counted safely', async () => {
    byHandle.set('handle-a', [{ page: 1, note: 'Saved' }]);
    const key = 'quirehut.reader:incomplete.pdf';
    localStorage.setItem(key, '[{');
    const { w, clear, history } = await privacy();
    for (const action of [clear, history]) {
      await action.trigger('click');
      await flushPromises();
      expect(calls.some((c) => c.name === 'setSettings' || c.name === 'clearPlaces')).toBe(false);
      expect(settings.keepRecents).toBe(true);
      expect(byHandle.size).toBe(1);
      expect(localStorage.getItem(key)).toBe('[{');
      expect(notices.at(-1)?.tone).toBe('error');
    }
    w.unmount();
  });

  it('keeps new earlier notes that arrived while the saved notes were being deleted', async () => {
    const key = 'quirehut.reader:legacy.pdf';
    localStorage.setItem(key, JSON.stringify([{ page: 0, note: 'Earlier' }]));
    const { w, clear } = await privacy();
    await clear.trigger('click');
    await flushPromises();
    const changed = JSON.stringify([{ page: 0, note: 'New text' }]);
    vi.mocked(call).mockImplementationOnce(async () => {
      localStorage.setItem(key, changed);
      return null;
    });
    await w.get('[role="dialog"] .danger').trigger('click');
    await flushPromises();
    expect(localStorage.getItem(key)).toBe(changed);
    expect(notices.at(-1)?.tone).toBe('error');
    w.unmount();
  });

  const changing = () => calls.filter((c) => c.name === 'setSettings' || c.name === 'clearPlaces');

  it.each(['clear', 'history'] as const)('deletes damaged notes only after a second question: %s', async (action) => {
    file = 'damaged';
    const view = await privacy();
    const { w } = view;
    view[action].element.focus();
    await view[action].trigger('click');
    await flushPromises();
    const first = w.get('[role="dialog"]');
    expect(first.text()).toContain('Saved notes couldn’t be read');
    expect(first.text()).toContain('Nothing has been deleted');
    expect(document.activeElement?.textContent).toBe('Cancel');
    await first.get('.danger').trigger('click');
    await flushPromises();
    // The second question starts on Cancel again, so pressing Enter twice deletes nothing.
    const second = w.get('[role="dialog"]');
    expect(w.findAll('[role="dialog"]')).toHaveLength(1);
    expect(second.text()).toContain('Delete the damaged notes');
    expect(second.text()).toContain('can’t undo this');
    expect(document.activeElement?.textContent).toBe('Cancel');
    expect(changing()).toHaveLength(0);
    await second.get('.danger').trigger('click');
    await flushPromises();
    expect(changing()).toHaveLength(1);
    expect(changing()[0]?.args).toMatchObject({ review: { revision: 8, damaged: true } });
    expect(file).toBe('readable');
    expect(settings.keepRecents).toBe(action === 'clear');
    expect(w.find('[role="dialog"]').exists()).toBe(false);
    expect(document.activeElement).toBe(view[action].element);
    w.unmount();
  });

  it('clears and turns history off as usual once damaged notes are deleted', async () => {
    file = 'damaged';
    const { w, clear, history } = await privacy();
    await clear.trigger('click');
    await flushPromises();
    for (let i = 0; i < 2; i++) {
      await w.get('[role="dialog"] .danger').trigger('click');
      await flushPromises();
    }
    for (const button of [clear, history]) {
      await button.trigger('click');
      await flushPromises();
      expect(w.find('[role="dialog"]').exists()).toBe(false);
    }
    expect(changing().map((c) => c.name)).toEqual(['clearPlaces', 'clearPlaces', 'setSettings']);
    expect(settings.keepRecents).toBe(false);
    w.unmount();
  });

  it('leaves damaged notes alone when either question is cancelled', async () => {
    file = 'damaged';
    const key = 'quirehut.reader:legacy.pdf';
    localStorage.setItem(key, JSON.stringify([{ page: 0, note: 'Earlier' }]));
    const { w, clear, history } = await privacy();
    for (const button of [clear, history])
      for (const step of [0, 1])
        for (const cancel of ['Escape', 'Cancel']) {
          button.element.focus();
          await button.trigger('click');
          await flushPromises();
          if (step) {
            await w.get('[role="dialog"] .danger').trigger('click');
            await flushPromises();
            expect(w.get('[role="dialog"]').text()).toContain('1 earlier note saved under 1 file name');
          }
          if (cancel === 'Escape') await w.get('[role="dialog"]').trigger('keydown', { key: 'Escape' });
          else await w.get('[role="dialog"] [autofocus]').trigger('click');
          await flushPromises();
          expect(w.find('[role="dialog"]').exists()).toBe(false);
          expect(document.activeElement).toBe(button.element);
        }
    expect(changing()).toHaveLength(0);
    expect(file).toBe('damaged');
    expect(settings.keepRecents).toBe(true);
    expect(localStorage.getItem(key)).not.toBeNull();
    w.unmount();
  });

  it.each(['clear', 'history'] as const)('keeps notes that became readable before the answer: %s', async (action) => {
    file = 'damaged';
    const key = 'quirehut.reader:legacy.pdf';
    localStorage.setItem(key, JSON.stringify([{ page: 0, note: 'Earlier' }]));
    const view = await privacy();
    const { w } = view;
    await view[action].trigger('click');
    await flushPromises();
    await w.get('[role="dialog"] .danger').trigger('click');
    await flushPromises();
    file = 'readable';
    byHandle.set('handle-a', [{ page: 1, note: 'Back again' }]);
    await w.get('[role="dialog"] .danger').trigger('click');
    await flushPromises();
    expect(byHandle.size).toBe(1);
    expect(settings.keepRecents).toBe(true);
    expect(localStorage.getItem(key)).not.toBeNull();
    expect(notices.at(-1)).toMatchObject({ title: 'Saved notes changed', tone: 'error' });
    await view[action].trigger('click');
    await flushPromises();
    expect(w.get('[role="dialog"]').text()).toContain('1 note in 1 file');
    w.unmount();
  });

  it.each(['clear', 'history'] as const)('offers to try again, never to delete, while notes are locked: %s', async (action) => {
    file = 'locked';
    byHandle.set('handle-a', [{ page: 1, note: 'Saved' }]);
    const view = await privacy();
    const { w } = view;
    const again = () => w.findAll('[role="dialog"] button').find((b) => b.text() === 'Try again');
    await view[action].trigger('click');
    await flushPromises();
    for (let i = 0; i < 2; i++) {
      const dialog = w.get('[role="dialog"]');
      expect(dialog.text()).toContain('Saved notes can’t be opened right now');
      expect(dialog.text()).not.toMatch(/delete/i);
      expect(dialog.find('.danger').exists()).toBe(false);
      await again()!.trigger('click');
      await flushPromises();
    }
    expect(calls.filter((c) => c.name === 'reviewPlaces')).toHaveLength(3);
    file = 'readable';
    await again()!.trigger('click');
    await flushPromises();
    expect(w.get('[role="dialog"]').text()).toContain('1 note in 1 file');
    // Another program takes the file after the question. The answer is not used a second time.
    file = 'locked';
    await w.get('[role="dialog"] .danger').trigger('click');
    await flushPromises();
    expect(w.get('[role="dialog"]').text()).toContain('Saved notes can’t be opened right now');
    expect(byHandle.size).toBe(1);
    expect(settings.keepRecents).toBe(true);
    file = 'readable';
    await again()!.trigger('click');
    await flushPromises();
    expect(w.get('[role="dialog"]').text()).toContain('1 note in 1 file');
    expect(byHandle.size).toBe(1);
    await w.get('[role="dialog"] [autofocus]').trigger('click');
    await flushPromises();
    expect(byHandle.size).toBe(1);
    w.unmount();
  });
});
