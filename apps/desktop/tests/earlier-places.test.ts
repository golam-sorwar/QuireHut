import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, onTestFinished, vi } from 'vitest';
import { computed, reactive, ref } from 'vue';
import type { FilePlaces } from '@/bindings/FilePlaces';
import ReadingPlaces from '@/editor/ReadingPlaces.vue';
import { clearedPlaces } from '@/editor/lastPlace';
import { editors } from '@/lib/carry';
import { editorKey } from '@/lib/editor';
import { closeTab, handovers, modeSetters, notices, settings, tabs, unsaved, type Tab } from '@/lib/store';
import PdfEditor from '@/views/PdfEditor.vue';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

const ending = { page: 4, note: 'Ending' };
const earlier: FilePlaces = {
  status: 'changed',
  id: 'previous',
  places: [{ page: 0, note: 'Opening' }, { page: 1, note: 'Middle' }, ending],
  lastPage: 4,
};
const current: FilePlaces = { status: 'found', id: 'current', places: [{ page: 0, note: 'New' }], lastPage: null };

beforeEach(() => {
  settings.keepRecents = true;
  notices.length = 0;
  call.mockReset().mockImplementation(async (name, args) => {
    if (name === 'filePlaces') return { ...current, earlier: 3 };
    if (name === 'earlierPlaces') return earlier;
    if (name === 'resolvePlaces') return args.keep ? { ...current, places: [...current.places, ...earlier.places] } : current;
    if (name === 'savePlaces') return { ...current, places: args.places };
    return null;
  });
});

async function reader(pages = 2) {
  const count = ref(pages);
  const tab = reactive({ file: { name: 'draft.pdf', handle: 'file' }, session: { session: 'session', version: 1 } });
  const goTo = vi.fn();
  const ed = {
    tab,
    current: ref(0),
    info: computed(() => ({ pages: Array.from({ length: count.value }, (_, i) => ({ label: String(i + 1) })) })),
    goTo,
  };
  const w = mount(ReadingPlaces, { global: { provide: { [editorKey as symbol]: ed } } });
  onTestFinished(() => w.unmount());
  await flushPromises();
  async function click(label: string) {
    await w
      .findAll('button')
      .find((b) => b.text() === label)!
      .trigger('click');
    await flushPromises();
  }
  return { w, tab, count, goTo, click };
}

it('keeps earlier notes private until requested, then keeps the reviewed set alongside new notes', async () => {
  const { w, click } = await reader();
  expect(w.text()).toContain('This file has changed. 3 earlier notes.');
  expect(w.text()).toContain('New');
  expect(w.text()).not.toContain('Opening');
  expect(call).not.toHaveBeenCalledWith('earlierPlaces', expect.anything());
  await click('Show them');
  expect(call).toHaveBeenCalledWith('earlierPlaces', { handle: 'session' });
  expect(w.text()).toContain('Opening');
  expect(w.text()).toContain('Page 5 (missing)');
  expect(w.get('.list').text()).not.toContain('Ending');
  await click('Keep for this version');
  expect(call).toHaveBeenCalledWith('resolvePlaces', { handle: 'session', id: 'previous', keep: true });
  expect(w.text()).not.toContain('earlier notes');
  expect(w.get('.list').text()).toContain('New');
  expect(w.get('.list').text()).toContain('Ending');
  expect(w.get('.list .go:disabled').text()).toContain('Page 5 (missing)');
});

it('deletes only the reviewed version after confirmation', async () => {
  const { w, click } = await reader();
  await click('Show them');
  await click('Delete');
  expect(call).not.toHaveBeenCalledWith('resolvePlaces', expect.anything());
  await click('Confirm delete');
  expect(call).toHaveBeenCalledWith('resolvePlaces', { handle: 'session', id: 'previous', keep: false });
  expect(w.text()).not.toContain('Opening');
  expect(w.get('.list').text()).toContain('New');
  expect(call).not.toHaveBeenCalledWith('savePlaces', expect.anything());
});

it('keeps missing pages when saving another note in a shorter file', async () => {
  call.mockResolvedValueOnce({ ...current, places: [ending] });
  const { w, goTo } = await reader();
  expect(w.get('.go:disabled').text()).toContain('Page 5 (missing)');
  await w.get('.go').trigger('click');
  expect(goTo).not.toHaveBeenCalled();
  await w.get('input').setValue('New');
  await w.get('form').trigger('submit');
  await flushPromises();
  expect(call).toHaveBeenCalledWith('savePlaces', { handle: 'session', places: [...current.places, ending] });
  expect(w.text()).toContain('Ending');
});

it('makes a missing page available again after undo without rewriting the notes', async () => {
  call.mockResolvedValueOnce({ ...current, places: [ending] });
  const { w, count, goTo } = await reader(5);
  count.value = 2;
  await flushPromises();
  expect(call).not.toHaveBeenCalledWith('savePlaces', expect.anything());
  expect(w.get('.go:disabled').text()).toContain('Ending');
  count.value = 5;
  await flushPromises();
  expect(w.text()).not.toContain('missing');
  await w.get('.go').trigger('click');
  expect(goTo).toHaveBeenCalledWith(4);
  expect(call).not.toHaveBeenCalledWith('savePlaces', expect.anything());
});

it('reports failed changes and keeps the draft, saved notes and earlier notes intact', async () => {
  const { w, click } = await reader();
  await click('Show them');
  call.mockRejectedValueOnce({ code: 'inputChanged' });
  await click('Keep for this version');
  expect(notices.at(-1)?.tone).toBe('error');
  expect(w.text()).toContain('Opening');
  expect(w.get('.list').text()).not.toContain('Opening');
  call.mockRejectedValueOnce({ code: 'inputChanged' });
  await w.get('input').setValue('Unsent');
  await w.get('form').trigger('submit');
  await flushPromises();
  expect(w.get('input').element.value).toBe('Unsent');
  expect(w.get('.list').text()).not.toContain('Unsent');
  call.mockRejectedValueOnce({ code: 'inputChanged' });
  await w.get('[aria-label="Remove place on page 1"]').trigger('click');
  await flushPromises();
  expect(w.get('.list').text()).toContain('New');
});

it('prevents an unreadable list being overwritten with just the next note', async () => {
  call.mockRejectedValueOnce({ code: 'inputChanged' });
  const { w, click } = await reader();
  expect(notices.at(-1)?.tone).toBe('error');
  expect(w.get('button[type="submit"]').attributes('disabled')).toBeDefined();
  await click('Try again');
  expect(w.get('.list').text()).toContain('New');
});

it.each(['switching files', 'replacing the original', 'clearing private notes'])(
  'discards a late review after %s',
  async (action) => {
    const { w, click, tab } = await reader();
    let resolve!: (value: FilePlaces) => void;
    call
      .mockReturnValueOnce(
        new Promise<FilePlaces>((done) => {
          resolve = done;
        }),
      )
      .mockResolvedValueOnce(current);
    await click('Show them');
    if (action === 'switching files') tab.session.session = 'other';
    else if (action === 'replacing the original') tab.session.version++;
    else clearedPlaces.value++;
    await flushPromises();
    resolve(earlier);
    await flushPromises();
    expect(w.text()).not.toContain('Opening');
    expect(w.text()).not.toContain('Keep for this version');
    expect(w.get('button[type="submit"]').attributes('disabled')).toBeUndefined();
  },
);

it('uses the same session for position and notes before and after replacing the original', async () => {
  const pages = [1, 2, 3].map((n) => ({ width: 400, height: 600, rotation: 0, label: String(n) }));
  const tab = reactive({
    kind: 'document',
    id: 'reader',
    title: 'draft.pdf',
    mode: 'view',
    file: { name: 'draft.pdf', handle: 'original' },
    session: { session: 'session', version: 1, info: { type: 'pdf', pages, fonts: [], attachments: [], outline: [] } },
  }) as unknown as Extract<Tab, { kind: 'document' }>;
  let finish!: () => void;
  const positionSaved = new Promise<void>((done) => {
    finish = done;
  });
  call.mockImplementation(async (name, args) => {
    if (name === 'filePlaces') return { ...current, lastPage: 1 };
    if (name === 'setLastPlace') return positionSaved;
    if (name === 'pickSave') return { name: 'draft.pdf', grant: 'grant' };
    if (name === 'saveSession') return { ...tab.session, version: 2 };
    if (name === 'savePlaces') return { ...current, places: args.places };
    return null;
  });
  tabs.push(tab);
  const w = mount(PdfEditor, {
    props: { tab },
    global: { stubs: { PageView: true, TileSurface: true, PdfInspector: true, ReadAloud: true } },
  });
  try {
    await flushPromises();
    expect(w.text()).toContain('Continued at page 2');
    expect(call).toHaveBeenCalledWith('filePlaces', { handle: 'session' });
    await w.get('[aria-label="Read aloud and reading tools"]').trigger('click');
    await flushPromises();
    const ed = editors.get(tab.id)!;
    expect(await ed.save(true)).toBe(true);
    expect(tab.session.version).toBe(2);
    ed.current.value = 2;
    await flushPromises();
    await w.get('.places input').setValue('After save');
    await w.get('.places form').trigger('submit');
    await flushPromises();
    expect(call).toHaveBeenCalledWith('savePlaces', {
      handle: 'session',
      places: [...current.places, { page: 2, note: 'After save' }],
    });
  } finally {
    closeTab(tab.id);
    w.unmount();
    handovers.delete(tab.id);
    modeSetters.delete(tab.id);
    unsaved.delete(tab.id);
  }
  expect(call).toHaveBeenCalledWith('setLastPlace', { handle: 'session', page: 2 });
  expect(call).not.toHaveBeenCalledWith('filePlaces', { handle: 'original' });
  expect(tabs).not.toContain(tab);
  expect(call).not.toHaveBeenCalledWith('close', { session: 'session' });
  finish();
  await flushPromises();
  expect(call).toHaveBeenCalledWith('close', { session: 'session' });
});

it('starts a new review closed even if the previous reply arrives as another file is opened', async () => {
  const { w, tab, click } = await reader();
  let resolve!: (value: FilePlaces) => void;
  call.mockReturnValueOnce(
    new Promise<FilePlaces>((done) => {
      resolve = done;
    }),
  );
  await click('Show them');
  resolve(earlier);
  tab.session.session = 'other';
  await flushPromises();
  expect(w.text()).toContain('Show them');
  expect(w.text()).not.toContain('Opening');
});

it('keeps temporary marks in the tab without consuming a same-named set of legacy notes', async () => {
  const key = 'quirehut.reader:draft.pdf';
  const raw = JSON.stringify([{ page: 0, note: 'Legacy' }]);
  localStorage.setItem(key, raw);
  onTestFinished(() => localStorage.removeItem(key));
  call.mockImplementation(async (name, args) => ({ ...current, id: '', places: name === 'savePlaces' ? args.places : [] }));
  const { w, tab, click } = await reader();
  await click('Keep');
  expect(localStorage.getItem(key)).toBe(raw);
  expect(w.text()).toContain('temporary file');
  expect(w.find('.list').exists()).toBe(false);
  await w.get('input').setValue('Only here');
  await w.get('form').trigger('submit');
  await flushPromises();
  tab.session.version++;
  await flushPromises();
  expect(w.get('.list').text()).toContain('Only here');
  expect(localStorage.getItem(key)).toBe(raw);
});

it('still closes the broker session when flushing the reading position fails', async () => {
  const tab = { kind: 'document', id: 'closing', session: { session: 'closing' } } as unknown as Tab;
  tabs.push(tab);
  handovers.set(tab.id, {
    unfinished: () => false,
    ready: async () => true,
    flushPosition: async () => {
      throw { code: 'inputChanged' };
    },
  });
  closeTab(tab.id);
  await flushPromises();
  expect(tabs).not.toContain(tab);
  expect(notices.at(-1)?.tone).toBe('error');
  expect(call).toHaveBeenCalledWith('close', { session: 'closing' });
});

it('keeps the previous version available when removing the final current note', async () => {
  const { w, click } = await reader();
  call.mockResolvedValueOnce({ id: '', status: 'changed', earlier: 3, places: [], lastPage: null });
  await w.get('[aria-label="Remove place on page 1"]').trigger('click');
  await flushPromises();
  expect(w.text()).not.toContain('temporary file');
  expect(w.text()).toContain('This file has changed. 3 earlier notes.');
  await click('Show them');
  expect(w.text()).toContain('Ending');
});
