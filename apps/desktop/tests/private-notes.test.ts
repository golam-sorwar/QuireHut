import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { h, reactive, ref } from 'vue';
import type { ReadingPlace } from '@/bindings/ReadingPlace';
import type { FileRefStatus } from '@/bindings/FileRefStatus';
import { editorKey } from '@/lib/editor';
import { settings } from '@/lib/store';
import * as bridge from '@/lib/bridge';
import { clearedPlaces } from '@/editor/lastPlace';
import PrivateNotes from '@/documents/privateNotes/PrivateNotes.vue';
import PageMark from '@/documents/privateNotes/PageMark.vue';

const stored = new Map<string, ReadingPlace[]>();
let status: FileRefStatus;
let failed: boolean;
let earlier: number | undefined;
const calls: string[] = [];
beforeEach(() => {
  localStorage.clear();
  stored.clear();
  calls.length = 0;
  settings.keepRecents = true;
  status = 'found';
  earlier = undefined;
  failed = false;
  vi.spyOn(bridge, 'call').mockImplementation((async (
    name: string,
    { handle, places }: { handle: string; places?: ReadingPlace[] },
  ) => {
    calls.push(name);
    if (name === 'savePlaces' && places) {
      if (failed) throw new Error('test write error');
      stored.set(handle, places);
    }
    return { id: 'ref-' + handle, status, places: [...(stored.get(handle) ?? [])], lastPage: null, earlier };
  }) as typeof bridge.call);
});
afterEach(() => {
  vi.restoreAllMocks();
  settings.keepRecents = true;
  localStorage.clear();
});
async function reader(handle = 'first', selection?: { page: number; text: string }) {
  const file = reactive({ handle: 'file-' + handle, name: 'Letter.docx' });
  const current = ref(0);
  const editor = {
    current,
    goTo: vi.fn(),
    tab: { file, session: { session: handle, version: 1 } },
    selected: ref(selection),
    info: ref({ pages: [{ label: 'i' }, { label: '2' }, { label: '3' }] }),
  };
  const global = { provide: { [editorKey as symbol]: editor } };
  const mark = mount(PageMark, { global, props: { page: 1 } });
  const panel = mount(PrivateNotes, {
    global,
    attachTo: document.body,
    slots: { link: ({ page }: { page: number }) => h('span', { class: 'link' }, 'Link ' + page) },
  });
  const open = async () => {
    panel.vm.open();
    await flushPromises();
  };
  const entry = () => panel.get<HTMLTextAreaElement>('[aria-label="Private note"]');
  const save = async (text: string) => {
    await entry().setValue(text);
    await panel.get('form').trigger('submit');
    await flushPromises();
  };
  const dispose = () => {
    panel.unmount();
    mark.unmount();
  };
  await flushPromises();
  return { panel, mark, open, entry, save, dispose, editor };
}

it('attaches quoted text to the original page and keeps files with the same name separate', async () => {
  const a = await reader('first', { page: 1, text: 'A selected sentence.' });
  await a.open();
  expect(a.panel.text()).toContain('Private notes stay on this computer. They are not in the file.');
  expect(a.panel.text()).toContain('A selected sentence.');
  expect(document.activeElement).toBe(a.entry().element);
  expect(a.panel.get('.link').text()).toBe('Link 1');
  a.entry().element.blur();
  await a.save('Reply on Friday');
  expect(document.activeElement).toBe(a.entry().element);
  expect(stored.get('first')).toEqual([{ page: 1, note: expect.stringMatching(/A selected sentence.*Reply on Friday/) }]);
  expect([...stored.keys()]).toEqual(['first']);
  expect(calls.every((c) => ['savePlaces', 'filePlaces'].includes(c))).toBe(true);
  expect(a.mark.get('button').attributes('aria-label')).toBe('Show private notes on page 2');
  await a.panel.get('[aria-label="Close private notes"]').trigger('click');
  await a.mark.get('button').trigger('click');
  await flushPromises();
  expect(a.panel.text()).toContain('Reply on Friday');
  await a.panel.get('li button').trigger('click');
  expect(a.editor.goTo).toHaveBeenCalledWith(1);
  const b = await reader('second');
  await b.open();
  expect(b.panel.text()).not.toContain('Reply on Friday');
  expect(b.mark.find('button').exists()).toBe(false);
  expect(localStorage.length).toBe(0);
  a.dispose();
  b.dispose();
});

it('reloads earlier places on open and merges newer reader bookmarks without dropping any', async () => {
  localStorage.setItem('quirehut.reader:Letter.docx', JSON.stringify([{ page: 2, note: 'Old bookmark' }]));
  const a = await reader();
  stored.set('first', [
    { page: 1, note: 'Earlier place' },
    { page: 1, note: '' },
  ]);
  await a.open();
  expect(a.panel.text()).toContain('Earlier place');
  expect(a.panel.text()).toContain('Old bookmark');
  expect(a.panel.text()).toContain('same name');
  stored.get('first')!.push({ page: 2, note: 'Another place' });
  await a.save('Keep all pages');
  expect(stored.get('first')).toHaveLength(4);
  expect(stored.get('first')).toContainEqual({ page: 1, note: '' });
  expect(stored.get('first')).toContainEqual({ page: 2, note: 'Another place' });
  expect(localStorage.getItem('quirehut.reader:Letter.docx')).toContain('Old bookmark');
  a.dispose();
});

it('keeps new notes only in this tab when history is disabled', async () => {
  settings.keepRecents = false;
  const a = await reader();
  a.editor.current.value = 1;
  await a.open();
  await a.save('Short lived');
  await a.open();
  expect(a.panel.text()).toContain('Short lived');
  expect(a.panel.text()).toContain('History is off');
  expect(a.mark.find('button').exists()).toBe(true);
  expect(calls).toEqual([]);
  a.dispose();
});

it('keeps the draft on errors and refuses overlong text instead of losing characters', async () => {
  const a = await reader();
  await a.open();
  await a.save('🌿'.repeat(301));
  expect(calls).not.toContain('savePlaces');
  expect(a.entry().element.value).toBe('🌿'.repeat(301));
  expect(a.panel.text()).toContain('300');
  failed = true;
  await a.save('Try later');
  expect(a.entry().element.value).toBe('Try later');
  expect(a.panel.find('[role="alert"]').exists()).toBe(true);
  failed = false;
  await a.save('🌿'.repeat(300));
  expect(stored.get('first')?.[0]?.note).toBe('🌿'.repeat(300));
  a.dispose();
});

it('protects prior places when the source becomes missing', async () => {
  stored.set('first', [{ page: 1, note: 'Do not replace' }]);
  const a = await reader();
  await a.open();
  status = 'missing';
  await a.save('Draft');
  expect(calls).not.toContain('savePlaces');
  expect(a.panel.find('[role="alert"]').exists()).toBe(true);
  expect(a.mark.find('button').exists()).toBe(false);
  expect(stored.get('first')).toHaveLength(1);
  a.dispose();
});

it('starts a new list for a changed file and says that there are earlier notes', async () => {
  status = 'changed';
  earlier = 2;
  const a = await reader();
  await a.open();
  expect(a.panel.text()).toContain('This file has changed. 2 earlier notes can be reviewed');
  await a.save('For the new version');
  expect(stored.get('first')).toEqual([{ page: 0, note: 'For the new version' }]);
  expect(a.panel.find('[role="alert"]').exists()).toBe(false);
  a.dispose();
});

it('reads the notes again after they were cleared elsewhere and keeps the text being written', async () => {
  stored.set('first', [{ page: 1, note: 'Cleared soon' }]);
  const a = await reader();
  await a.open();
  await a.entry().setValue('Not saved yet');
  stored.clear();
  clearedPlaces.value++;
  await flushPromises();
  expect(a.panel.text()).not.toContain('Cleared soon');
  expect(a.entry().element.value).toBe('Not saved yet');
  a.dispose();
});
