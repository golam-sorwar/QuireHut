import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { defineComponent, markRaw, ref } from 'vue';
import type { Desk } from '@/lib/markdown/desk';
import { Lines, type Span } from '@/lib/markdown/text';
import type { MdChange } from '@/bindings/MdChange';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { NoteFile } from '@/bindings/NoteFile';
import { decodeLink, label, type Place } from '@/notes/links/place';
import { useLinkTarget } from '@/notes/links/target';
import AddToNote from '@/notes/links/AddToNote.vue';
import NoteLinks from '@/notes/links/NoteLinks.vue';
import { note } from './workspace-examples';

const { send, openLinked, openReminder } = vi.hoisted(() => ({ send: vi.fn(), openLinked: vi.fn(), openReminder: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: send }));
vi.mock('@/lib/store', async (real) => ({ ...(await real<typeof import('@/lib/store')>()), openReminder }));
vi.mock('@/notes/jump', () => ({ openLinked }));
enableAutoUnmount(afterEach);
const linked: Place = {
  id: 'a'.repeat(32),
  key: '47d57217-d353-46c8-a66c-ad48a85185cb',
  name: 'contract.pdf',
  page: 3,
};
const raw = JSON.stringify({ version: 1, ...linked });
const file: OpenedFile = { name: linked.name, handle: 'opaque-handle', revision: 'r', bytes: 42, error: null, info: null };
const written: NoteFile[] = [];
const full = { ...note, text: 'First line\n\nLast line', links: ['other format'] };
const list = { notes: [{ ...full, text: 'First line' }], deleted: [] };
beforeEach(() => {
  vi.resetAllMocks();
  written.length = 0;
  send.mockImplementation(async (name, { ask }) => {
    if (name === 'linkFile') return linked.id;
    if (name === 'placeStatus' || name === 'findPlace') return 'found';
    if (ask.act === 'list' || ask.act === 'choose') return list;
    if (ask.act === 'read') return full;
    if (ask.act === 'save') {
      written.push(ask.note);
      return { ...ask.note, id: ask.note.id || 'created', revision: 'new revision' };
    }
    throw new Error('Unexpected request');
  });
});
it('validates versioned note links before using any part of the header', () => {
  expect(decodeLink(raw)).toEqual(linked);
  expect(label(linked)).toBe('contract.pdf, page 3');
  for (const patch of [
    { version: 2 },
    { name: '/tmp/contract.pdf' },
    { name: '..\\contract.pdf' },
    { id: 'contract.pdf' },
    { key: '' },
    { page: 0 },
    { page: 1.5 },
    { page: 1, cells: 'B7' },
    { page: undefined, cells: 'B0' },
    { page: undefined, cells: 'B1:C1+1' },
    { quote: '🏡'.repeat(201) },
    { path: '/private/location' },
  ])
    expect(decodeLink(JSON.stringify({ version: 1, ...linked, ...patch }))).toBeUndefined();
  for (const value of ['not JSON', 'null', '[]', '{}']) expect(decodeLink(value)).toBeUndefined();
});
function add(props = {}) {
  return mount(AddToNote, { props: { file, page: 3, ...props }, attachTo: document.body, global: { stubs: { teleport: true } } });
}
async function click(wrapper: ReturnType<typeof add> | ReturnType<typeof show>, text: string) {
  const button = wrapper.findAll('button').find((b) => b.text() === text || b.attributes('aria-label') === text);
  if (!button) throw new Error('Missing button ' + text + ' in ' + wrapper.text());
  await button.trigger('click');
  await flushPromises();
}
function register(save: () => Promise<boolean>) {
  const changed = vi.fn();
  mount(
    defineComponent({
      setup() {
        useLinkTarget(save, changed);
        return () => null;
      },
    }),
  );
  return changed;
}
it('waits for confirmation, saves a capped quote by code point, and opens the new note', async () => {
  const changed = register(async () => true);
  const wrapper = add({ quote: '🏡'.repeat(201) });
  expect(send).not.toHaveBeenCalled();
  await click(wrapper, 'Add to note');
  expect(send).not.toHaveBeenCalledWith('linkFile', expect.anything());
  await wrapper.get('input[aria-label="Note title"]').setValue('Contract review');
  await wrapper.get('form').trigger('submit');
  await flushPromises();
  expect(send).toHaveBeenCalledWith('linkFile', { handle: file.handle });
  expect(written[0]).toMatchObject({ title: 'Contract review', id: '', text: '' });
  const text = written[0]!.links[0]!;
  expect(text).not.toContain(file.handle);
  expect(decodeLink(text)).toMatchObject({ name: 'contract.pdf', page: 3, id: linked.id, quote: '🏡'.repeat(200) });
  expect(changed).toHaveBeenCalledWith(list, expect.objectContaining({ id: 'created' }));
  expect(openReminder).toHaveBeenCalledWith('created');
});
it('uses only the reviewed text and refuses a transfer when its source is no longer active', async () => {
  const wrapper = add({ file: undefined, page: undefined, title: 'Review', body: async () => 'Changed' });
  wrapper.vm.start(undefined, { text: 'Selected words', current: () => true });
  await flushPromises();
  await wrapper.get('form').trigger('submit');
  await flushPromises();
  expect(written.map((n) => n.text)).toEqual(['Selected words']);
  wrapper.vm.start(undefined, { text: 'Do not write', current: () => false });
  await flushPromises();
  await wrapper.get('form').trigger('submit');
  await flushPromises();
  expect(written).toHaveLength(1);
});

it('adds a cell range to the full saved body, preserves other links and refreshes the open notebook', async () => {
  const save = vi.fn().mockResolvedValue(true);
  register(save);
  const wrapper = add({ file: { ...file, name: 'orders.xlsx' }, page: undefined, sheet: 'Invoices', cells: 'B7:C9' });
  await click(wrapper, 'Add to note');
  expect(save).toHaveBeenCalled();
  await wrapper.get('select').setValue(note.id);
  await wrapper.get('form').trigger('submit');
  await flushPromises();
  expect(send).toHaveBeenCalledWith('notebook', { ask: { act: 'read', id: note.id } });
  expect(written[0]).toMatchObject({ ...full, links: ['other format', expect.any(String)] });
  const place = decodeLink(written[0]!.links[1]!)!;
  expect(label(place)).toBe('orders.xlsx, Invoices, B7:C9');
  expect(openReminder).toHaveBeenCalledWith(note.id);
});
it('leaves a conflicting editor draft and its original alone', async () => {
  register(async () => false);
  const wrapper = add();
  await click(wrapper, 'Add to note');
  expect(wrapper.text()).toContain('Save');
  expect(send).not.toHaveBeenCalled();
  expect(openReminder).not.toHaveBeenCalled();
});
it('chooses a notebook folder on first use and cancels without linking a file', async () => {
  send.mockResolvedValueOnce(null);
  const wrapper = add();
  await click(wrapper, 'Add to note');
  await click(wrapper, 'Choose a folder');
  expect(send).toHaveBeenCalledWith('notebook', { ask: { act: 'choose' } });
  await click(wrapper, 'Cancel');
  expect(send).not.toHaveBeenCalledWith('linkFile', expect.anything());
  expect(written).toHaveLength(0);
});
function show(links = [raw], save = async () => true) {
  return mount(NoteLinks, { props: { note: { ...note, links }, save }, attachTo: document.body });
}
it('opens B7 on the recorded sheet only after saving the active note and checking its file', async () => {
  const saved = vi.fn().mockResolvedValue(true);
  const place = { ...linked, name: 'orders.xlsx', page: undefined, sheet: 'Late', cells: 'B7' };
  const wrapper = show([JSON.stringify({ version: 1, ...place })], saved);
  await click(wrapper, 'orders.xlsx, Late, cell B7');
  expect(saved).toHaveBeenCalled();
  expect(send).toHaveBeenCalledWith('placeStatus', { id: linked.id });
  expect(openLinked).toHaveBeenCalledWith(place, note.id);
});
it.each(['changed', 'missing'])('blocks a %s file until a matching file is found', async (status) => {
  send.mockResolvedValueOnce(status).mockResolvedValueOnce('changed');
  const wrapper = show();
  await click(wrapper, 'contract.pdf, page 3');
  if (status === 'missing') expect(wrapper.text()).toContain('contract.pdf was moved or deleted.');
  await click(wrapper, 'Find the file');
  expect(send).toHaveBeenCalledWith('findPlace', { id: linked.id });
  expect(openLinked).not.toHaveBeenCalled();
  await click(wrapper, 'Find the file');
  expect(openLinked).toHaveBeenCalledWith(linked, note.id);
});
it('removes just the requested missing link while keeping unreadable ones untouched', async () => {
  send.mockResolvedValueOnce('missing');
  const wrapper = show(['old format', raw]);
  await click(wrapper, 'contract.pdf, page 3');
  await click(wrapper, 'Keep the note without the link');
  expect(wrapper.emitted('links')).toEqual([[['old format']]]);
  expect(openLinked).not.toHaveBeenCalled();
});
it('does not navigate on a failed save or on a delayed response for a different note', async () => {
  const wrapper = show([raw], async () => false);
  await click(wrapper, 'contract.pdf, page 3');
  expect(send).not.toHaveBeenCalled();
  let resolve!: (s: string) => void;
  send.mockReturnValueOnce(
    new Promise((done) => {
      resolve = done;
    }),
  );
  await wrapper.setProps({ save: async () => true });
  await click(wrapper, 'contract.pdf, page 3');
  await wrapper.setProps({ note: { ...note, id: 'other', links: [] } });
  resolve('found');
  await flushPromises();
  expect(openLinked).not.toHaveBeenCalled();
});
function editor(text: string, at = text.length) {
  const lines = new Lines(text);
  const selection = ref<Span>({ start: at, end: at }),
    version = ref(0);
  const edit = (change: MdChange) => {
    lines.apply(change.edits);
    selection.value = change.selection;
    version.value++;
    return true;
  };
  return markRaw({ lines, selection, version, edit, extras: ref([]) }) as unknown as Desk;
}
const from = { ...note, id: 'a'.repeat(32), title: 'Kitchen message' };
const to = { ...note, id: 'b'.repeat(32), title: 'Campus visit' };
it('does not record wiki examples in code as backlinks or pick an ambiguous self-link', async () => {
  const desk = editor('`[[Campus visit]]`\n~~~\n[[Campus visit]]\n~~~\n    [[Campus visit]]\n[[Kitchen message]]');
  const other = { ...from, id: 'c'.repeat(32) };
  const wrapper = mount(NoteLinks, { props: { note: from, notes: [from, to, other], save: async () => true, desk } });
  desk.version.value++;
  await flushPromises();
  expect(wrapper.emitted('links')).toBeUndefined();
});
it('completes double brackets with the keyboard without duplicating closing brackets, and follows a rename by id', async () => {
  const desk = editor('See [[cam]]', 9);
  const wrapper = mount(NoteLinks, { props: { note: from, notes: [from, to], save: async () => true, desk } });
  expect(wrapper.text()).toContain('Campus visit');
  const key = new KeyboardEvent('keydown', { key: 'Enter', cancelable: true });
  wrapper.vm.key(key);
  await flushPromises();
  expect(key.defaultPrevented).toBe(true);
  expect(desk.lines.all()).toBe('See [[Campus visit]]');
  const links = wrapper.emitted<[string[]]>('links')![0]![0];
  expect(links).toHaveLength(1);
  const linkedFrom = { ...from, text: desk.lines.all(), links };
  const renamed = { ...to, title: 'Autumn visit' };
  await wrapper.setProps({ note: linkedFrom, notes: [linkedFrom, renamed] });
  expect(wrapper.text()).toContain('Autumn visit');
  await click(wrapper, 'Autumn visit');
  expect(wrapper.emitted('open')).toEqual([[to.id]]);
  await wrapper.setProps({ note: renamed, desk: editor('') });
  expect(wrapper.text()).toContain('Linked from');
  await click(wrapper, 'Kitchen message');
  expect(wrapper.emitted('open')).toEqual([[to.id], [from.id]]);
});
it('does not silently choose another note with the same title or retain a deleted reference', async () => {
  const other = { ...to, id: 'c'.repeat(32) };
  const desk = editor('See ');
  const wrapper = mount(NoteLinks, { props: { note: from, notes: [from, to, other], save: async () => true, desk } });
  desk.edit({ edits: [{ range: { start: 4, end: 4 }, text: '[[Campus visit]]' }], selection: { start: 20, end: 20 } });
  await flushPromises();
  expect(wrapper.emitted('links')).toBeUndefined();
  await wrapper.setProps({ notes: [from, to] });
  desk.edit({ edits: [{ range: { start: 20, end: 20 }, text: '.' }], selection: { start: 21, end: 21 } });
  await flushPromises();
  const links = wrapper.emitted<[string[]]>('links')![0]![0];
  await wrapper.setProps({ note: { ...from, links: [...links, raw] } });
  desk.edit({ edits: [{ range: { start: 4, end: 21 }, text: '' }], selection: { start: 4, end: 4 } });
  await flushPromises();
  expect(wrapper.emitted('links')!.at(-1)).toEqual([[raw]]);
});

it('copies a linked file into the notebook and opens the copy without looking for the original', async () => {
  const before = send.getMockImplementation()!;
  send.mockImplementation(async (name, args) => {
    if (name === 'openPlace') return file;
    if (args.ask?.act === 'keepAttachment') return 'attachments/contract.pdf';
    return before(name, args);
  });
  const wrapper = show(['old format', raw]);
  await click(wrapper, 'Copy into the notebook');
  const [links] = wrapper.emitted('links')!.at(-1) as [string[]];
  expect(links[0]).toBe('old format');
  const place = decodeLink(links[1]!)!;
  expect(place).toEqual({ ...linked, copy: 'attachments/contract.pdf' });
  expect(send).toHaveBeenCalledWith('forget', { handles: [file.handle] });
  await wrapper.setProps({ note: { ...note, links } });
  send.mockClear();
  await click(wrapper, 'contract.pdf, page 3');
  expect(openLinked).toHaveBeenCalledWith(place, note.id);
  expect(send).not.toHaveBeenCalledWith('placeStatus', expect.anything());
  // A copy that is gone is named, and the link can lead to the original again.
  openLinked.mockRejectedValueOnce(new Error('gone'));
  await click(wrapper, 'contract.pdf, page 3');
  await click(wrapper, 'Use the original file');
  expect(decodeLink((wrapper.emitted('links')!.at(-1) as [string[]])[0][1]!)).toEqual(linked);
});
