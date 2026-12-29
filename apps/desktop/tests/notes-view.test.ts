import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { NoteFile } from '@/bindings/NoteFile';
import type { MarkdownAsk } from '@/bindings/MarkdownAsk';
import { picture } from '@/notes/pictures';
import { unsaved } from '@/lib/store';
import NotesView from '@/views/NotesView.vue';
import { note } from './workspace-examples';

const send = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (original) => ({ ...(await original<typeof import('@/lib/bridge')>()), call: send }));

// A short part from the Markdown worker, after a heading containing a surrogate pair.
const task = { ...note, text: '# 🍐\n\n- [ ] Bring the forms.' };
const at = task.text.indexOf('-');
const range = { start: at, end: task.text.length };
const part = [5, 0, 0, at, range.end];
const block = { range, attributes: {}, inlines: [], next: 3 };
const piece = {
  part,
  assets: [],
  html: [],
  hues: [],
  names: [],
  blocks: [
    { ...block, kind: { type: 'list', tight: true }, parent: null },
    { ...block, kind: { type: 'item', task: false }, parent: 0 },
    { ...block, kind: { type: 'paragraph' }, parent: 1, inlines: [{ range, kind: { type: 'text' }, text: note.text }] },
  ],
};
let session = 0;
const frame = { state: { lineEnd: '\n' }, parts: [part], headings: [], diagnostics: [], meta: [] };
function markdown(ask: MarkdownAsk) {
  if (ask.act === 'new') return { session: String(++session), text: ask.text, frame };
  if (ask.act === 'wish')
    return { answer: ask.wish.ask === 'look' ? { type: 'pieces', data: [piece] } : { type: 'frame', data: frame } };
}
const book = vi.fn();
const saves: NoteFile[] = [];
let list: NoteFile[], deleted: NoteFile[];
const cleanup: (() => void)[] = [];
beforeEach(() => {
  // These tests write into the source. What the finished look does is in notes-finished.test.ts.
  localStorage.setItem('quirehut-studio-layout', JSON.stringify({ 'notes.source': true }));
  list = [note];
  deleted = [];
  saves.length = 0;
  send.mockImplementation(async (name, { ask }) => (name === 'markdown' ? markdown(ask) : book(ask)));
  book.mockImplementation((ask) => {
    switch (ask.act) {
      case 'list':
      case 'choose':
        return { notes: list, deleted };
      case 'read':
        return [...list, ...deleted].find((item) => item.id === ask.id);
      case 'save': {
        saves.push(ask.note);
        return { ...ask.note, id: ask.note.id || 'new', revision: 'v' + saves.length, modified: note.modified };
      }
      case 'delete':
        deleted = list;
        list = [];
        return deleted[0];
      case 'restore':
        list = deleted;
        deleted = [];
        return list[0];
      case 'asset':
        return 'assets/img-1.png';
    }
    throw new Error('Unexpected request');
  });
});
afterEach(async () => {
  cleanup.splice(0).forEach((close) => close());
  await flushPromises();
  vi.resetAllMocks();
});

async function setup(extra = {}) {
  const wrapper = mount(NotesView, { props: { id: 'notes', ...extra }, attachTo: document.body });
  cleanup.push(() => wrapper.unmount());
  await flushPromises();
  const button = (label: string) => {
    const b = wrapper.findAll('button').find((b) => b.text() === label || b.attributes('aria-label') === label);
    if (!b) throw new Error('Missing button ' + label);
    return b;
  };
  const click = async (label: string) => {
    await button(label).trigger('click');
    await flushPromises();
  };
  return { wrapper, click };
}
describe('the notebook', () => {
  it('leaves a menu open that was opened while a new note was still being made', async () => {
    const { wrapper } = await setup();
    let go = () => {};
    send.mockImplementation(async (name, { ask }) => {
      if (name === 'markdown' && ask.act === 'new') await new Promise<void>((ok) => (go = ok));
      return name === 'markdown' ? markdown(ask) : book(ask);
    });
    const title = wrapper.get<HTMLElement>('[data-title="View"]');
    await wrapper.get('.main-actions .primary').trigger('click');
    title.element.focus();
    await title.trigger('click');
    await vi.waitFor(() => expect(send.mock.lastCall![1].ask.act).toBe('new'));
    go();
    await flushPromises();
    expect(wrapper.get('[aria-label="Title"]').element).toHaveProperty('value', '');
    expect(title.attributes('aria-expanded')).toBe('true');
    expect(document.activeElement?.closest('.menu')).toBeTruthy();
  });
  it('lets the user choose a folder, then puts the cursor in a new note without asking for a title', async () => {
    book.mockReturnValueOnce(null);
    const { wrapper, click } = await setup({ newNote: true });
    expect(wrapper.text()).toContain('Your notes are normal files. Choose where to keep them.');
    expect(wrapper.text()).toContain('QuireHut Notes');
    expect(wrapper.text()).toContain('Documents');
    await click('Choose a folder');
    expect(document.activeElement).toBe(wrapper.get('textarea').element);
    await wrapper.get('textarea').setValue('The forms arrived.');
    expect(unsaved.get('notes')?.()).toBe(true);
    await vi.waitFor(() => expect(saves).toHaveLength(1));
    expect(saves[0]).toMatchObject({ title: 'The forms arrived.', text: 'The forms arrived.', id: '', revision: '' });
    expect(unsaved.get('notes')?.()).toBe(false);
  });
  it('opens a new note with one click and flushes before changing routes', async () => {
    const { wrapper, click } = await setup();
    await click('New note');
    expect(document.activeElement).toBe(wrapper.get('textarea').element);
    await wrapper.get('textarea').setValue('Remember Tuesday');
    await wrapper.setProps({ routeSerial: 2, noteId: note.id });
    await flushPromises();
    expect(saves.at(-1)?.text).toBe('Remember Tuesday');
    expect(wrapper.get('textarea').element.value).toBe(note.text);
  });
  it('searches inside 1,000 notes while typing and ignores earlier answers that arrive late', async () => {
    list = Array.from({ length: 1000 }, (_, i) => ({ ...note, id: String(i), title: 'Meeting ' + i }));
    const { wrapper } = await setup();
    expect(wrapper.findAll('time').length).toBeLessThan(150);
    let resolve!: (value: unknown) => void;
    book
      .mockReturnValueOnce(
        new Promise((done) => {
          resolve = done;
        }),
      )
      .mockReturnValueOnce({ notes: [list[993]], deleted: [] });
    const search = wrapper.get('input[type=search]');
    await search.setValue('min');
    await vi.waitFor(() => expect(book).toHaveBeenCalledWith({ act: 'search', query: 'min' }));
    await search.setValue('minutes');
    await vi.waitFor(() => expect(wrapper.text()).toContain('Meeting 993'));
    resolve({ notes: [list[5]], deleted: [] });
    await flushPromises();
    expect(wrapper.text()).toContain('Meeting 993');
    expect(wrapper.findAll('time')).toHaveLength(1);
  });
  it('queues a title or tag change without waiting for the body autosave timer', async () => {
    const { wrapper } = await setup({ noteId: note.id });
    await wrapper.get('input[aria-label="Title"]').setValue('Classroom');
    await flushPromises();
    expect(saves).toHaveLength(1);
    expect(saves[0]).toMatchObject({ title: 'Classroom', text: note.text, revision: note.revision });
    await wrapper.get('input[aria-label="Tags"]').setValue('course, work');
    await flushPromises();
    expect(saves[1]).toMatchObject({ title: 'Classroom', text: note.text, revision: 'v1', tags: ['course', 'work'] });
    expect(unsaved.get('notes')?.()).toBe(false);
  });
  it('waits for the first note id before writing newer metadata and typing together', async () => {
    const { wrapper } = await setup({ newNote: true });
    let finish!: (value: NoteFile) => void;
    book.mockReturnValueOnce(new Promise((done) => (finish = done)));
    const title = wrapper.get('input[aria-label="Title"]');
    await title.setValue('Cl');
    await flushPromises();
    expect(book).toHaveBeenCalledWith(
      expect.objectContaining({ act: 'save', note: expect.objectContaining({ id: '', title: 'Cl', text: '' }) }),
    );
    await title.setValue('Classroom');
    await wrapper.get('input[aria-label="Tags"]').setValue('work');
    await wrapper.get('textarea').setValue('Add the chairs.');
    expect(saves).toHaveLength(0);
    expect(unsaved.get('notes')?.()).toBe(true);
    finish({ ...note, id: 'created', revision: 'first', title: 'Cl', text: '' });
    await vi.waitFor(() => expect(saves).toHaveLength(1));
    expect(saves[0]).toMatchObject({
      id: 'created',
      revision: 'first',
      text: 'Add the chairs.',
      title: 'Classroom',
      tags: ['work'],
    });
    expect(unsaved.get('notes')?.()).toBe(false);
  });
  it('keeps new typing and the saved revision if a save overlaps another change', async () => {
    const { wrapper, click } = await setup({ noteId: note.id });
    let resolve!: (value: NoteFile) => void;
    book.mockReturnValueOnce(
      new Promise((done) => {
        resolve = done;
      }),
    );
    await wrapper.get('input[aria-label="Title"]').setValue('Changed title');
    await click('Save');
    await wrapper.get('textarea').setValue('Changed again');
    resolve({ ...note, title: 'Changed title', revision: 'r2' });
    await vi.waitFor(() => expect(saves.at(-1)).toMatchObject({ text: 'Changed again', revision: 'r2', title: 'Changed title' }));
  });
  it('keeps the original and the draft on conflict and can save the draft as a new note', async () => {
    const { wrapper, click } = await setup({ noteId: note.id });
    await wrapper.get('textarea').setValue('My version');
    book.mockRejectedValueOnce({ code: 'invalidRequest', detail: 'this note changed outside QuireHut' });
    await click('New note');
    expect(wrapper.text()).toContain('changed outside');
    expect(wrapper.get('textarea').element.value).toBe('My version');
    expect(unsaved.get('notes')?.()).toBe(true);
    await click('Save as new note');
    expect(saves.at(-1)).toMatchObject({ id: '', revision: '', text: 'My version' });
  });
  it('returns to the toolbar on Escape without adding an indent', async () => {
    const { wrapper } = await setup({ newNote: true });
    await wrapper.get('textarea').trigger('keydown', { key: 'Escape' });
    expect(document.activeElement?.textContent?.trim()).toBe('Preview');
    expect(saves).toHaveLength(0);
  });
  it('pins, renames and tags a note in one save', async () => {
    const { wrapper, click } = await setup({ noteId: note.id });
    await click('Pin note');
    await wrapper.get('input[aria-label="Title"]').setValue('Team lunch');
    await wrapper.get('input[aria-label="Tags"]').setValue('work, travel, work');
    await click('Save');
    expect(saves.at(-1)).toMatchObject({ id: note.id, pinned: true, title: 'Team lunch', tags: ['work', 'travel'] });
    await click('Pinned');
    expect(wrapper.text()).toContain('Team lunch');
  });
  it('ticks the right Markdown item and saves its source, including text before this part', async () => {
    list = [task];
    const { wrapper, click } = await setup({ noteId: note.id });
    await click('Preview');
    await wrapper.get('input[type=checkbox]').setValue(true);
    await click('Save');
    await vi.waitFor(() => expect(saves.at(-1)?.text).toBe('# 🍐\n\n- [x] Bring the forms.'));
  });
  it('reads deleted notes without editing them, then restores', async () => {
    const { wrapper, click } = await setup({ noteId: note.id });
    await click('Delete note');
    expect(book).toHaveBeenCalledWith({ act: 'delete', id: note.id, revision: note.revision });
    await click('Deleted');
    await wrapper.get('button[aria-label="Next meeting"]').trigger('click');
    await flushPromises();
    expect(wrapper.find('textarea').exists()).toBe(false);
    await click('Restore');
    expect(book).toHaveBeenCalledWith({ act: 'restore', id: note.id });
    expect(wrapper.get('textarea').element.value).toBe(note.text);
  });
  it('pastes a picture through the notebook and stores only a relative Markdown reference', async () => {
    const { wrapper, click } = await setup({ newNote: true });
    await wrapper
      .get('textarea')
      .trigger('paste', { clipboardData: { files: [new File(['test'], 'test.png', { type: 'image/png' })] } });
    await vi.waitFor(() =>
      expect(book).toHaveBeenCalledWith({ act: 'asset', data: expect.stringMatching(/^data:image\/png;base64,/) }),
    );
    await click('Save');
    expect(saves.at(-1)?.text).toBe('![Picture](assets/img-1.png)');
  });
  it('uses the new id for the next save after importing a plain file as a copy', async () => {
    const { wrapper, click } = await setup({ noteId: note.id });
    book.mockReturnValueOnce({ ...note, id: 'copy', revision: 'copied', title: 'Mine' });
    await wrapper.get('input[aria-label="Title"]').setValue('Mine');
    await click('Save');
    expect(wrapper.text()).toContain('Saved a copy');
    await wrapper.get('input[aria-label="Title"]').setValue('Mine again');
    await click('Save');
    expect(saves.at(-1)).toMatchObject({ id: 'copy', revision: 'copied' });
    expect(wrapper.text()).toContain(note.title);
  });
  it('only asks the notebook for pictures in its own assets folder', async () => {
    const box = document.createElement('span');
    for (const address of ['https://example.invalid/a.png', '../a.png', 'assets/../b.png', 'assets/b.svg']) {
      await picture(box, { address }, 'Outside picture');
      expect(box.querySelector('img')).toBeNull();
    }
    expect(send).not.toHaveBeenCalled();
    book.mockReturnValueOnce('data:image/png;base64,QQ==');
    await picture(box, { address: 'assets/abc.png' }, 'Diagram');
    expect(box.querySelector('img')?.alt).toBe('Diagram');
    expect(book).toHaveBeenCalledWith({ act: 'image', reference: 'assets/abc.png' });
  });
  it('can retry loading a notebook without dropping into a new folder', async () => {
    book.mockRejectedValueOnce({ code: 'invalidRequest', detail: 'the folder was moved' });
    const { wrapper, click } = await setup();
    expect(wrapper.text()).toContain('folder was moved');
    await click('Try again');
    expect(wrapper.text()).toContain(note.title);
  });
  it('isolates the Notes start scene classes from the workspace container', async () => {
    book.mockReturnValueOnce(null);
    const { wrapper } = await setup();
    expect(wrapper.classes()).toContain('notes-workspace');
    const scene = wrapper.get('section.studio-scene');
    expect(scene.classes()).toContain('studio-scene-notes');
    expect(scene.classes()).not.toContain('notes-workspace');
  });
});
