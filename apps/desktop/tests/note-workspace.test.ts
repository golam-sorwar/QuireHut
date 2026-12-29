import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { it, expect, vi, beforeEach, afterEach } from 'vitest';
import type { NoteFile } from '@/bindings/NoteFile';
import NotesView from '@/views/NotesView.vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { dropped } from '@/lib/store';
import { today } from '@/notes/board/tasks';
import { note } from './workspace-examples';
const call = vi.hoisted(() => vi.fn());
import { AppError } from '@/lib/bridge';
vi.mock('@/lib/bridge', async (original) => ({ ...(await original<typeof import('@/lib/bridge')>()), call }));
let notes: NoteFile[];
let wrapper: VueWrapper;
async function setup() {
  wrapper = mount(NotesView, { attachTo: document.body, props: { id: 'workspace' } });
  await flushPromises();
}
async function press(name: string) {
  const button = wrapper.findAll('button').find((b) => b.attributes('aria-label') === name || b.text() === name);
  expect(button, name).toBeDefined();
  await button!.trigger('click');
  await flushPromises();
}
beforeEach(() => {
  // These tests write into the source. What the finished look does is in notes-finished.test.ts.
  localStorage.setItem('quirehut-studio-layout', JSON.stringify({ 'notes.source': true }));
  notes = [
    { ...note, id: 'a', title: 'Reading', text: '- [ ] Read the chapter', tags: ['folder/Work', 'school'] },
    { ...note, id: 'b', title: today(), text: '- [ ] Prepare tea', tags: ['home'] },
  ];
  let serial = 0;
  call.mockImplementation(async (name, args) => {
    const ask = args?.ask;
    if (name === 'markdown') {
      const frame = { state: { lineEnd: '\n' }, parts: [], headings: [], diagnostics: [], meta: [] };
      if (ask.act === 'new') return { session: String(++serial), text: ask.text, frame };
      if (ask.act === 'wish') return { answer: { type: 'frame', data: frame } };
    }
    if (name === 'pickFiles') return [{ name: 'Campus.pdf', handle: 'opaque-file' }];
    if (name === 'linkFile') return 'c'.repeat(32);
    if (name === 'notebook') {
      if (ask.act === 'list' || ask.act === 'search') return { notes, deleted: [] };
      if (ask.act === 'read') return notes.find((n) => n.id === ask.id);
      if (ask.act === 'save') {
        const updated = { ...ask.note, revision: 'changed', id: ask.note.id || 'created' };
        notes = [updated, ...notes.filter((n) => n.id !== updated.id)];
        return updated;
      }
    }
  });
});
afterEach(() => {
  wrapper?.unmount();
  vi.clearAllMocks();
});
it('inserts a table, adds a checklist row, then links a file without dropping the draft', async () => {
  await setup();
  await press('Insert table');
  await press('Add an item');
  await press('Link a place');
  await press('Choose a file');
  await press('Add link');
  await vi.waitFor(() => expect(notes[0]!.links.some((s) => s.includes('Campus.pdf'))).toBe(true));
  expect(notes[0]!.text).toContain('| ---');
  expect(notes[0]!.text).toContain('Read the chapter');
  expect(notes[0]!.text.match(/- \[ \]/g)).toHaveLength(2);
  expect(wrapper.get('[aria-label="Linked places"]').text()).toContain('Campus.pdf');
});
it('loads the last live note and explicitly saved searches without keeping search history', async () => {
  const original = call.getMockImplementation()!;
  call.mockImplementation(async (name, args) => {
    const ask = args?.ask;
    if (name === 'notebook' && ask.act === 'preferences') return { book: 'chosen', searches: ['deadline'], lastNote: 'b' };
    return original(name, args);
  });
  await setup();
  expect(wrapper.get<HTMLInputElement>('[aria-label="Title"]').element.value).toBe(today());
  await press('Search for deadline');
  const search = wrapper.get<HTMLInputElement>('[aria-label="Search notes"]');
  await search.setValue('temporary');
  expect(JSON.stringify(call.mock.calls.filter((c) => c[1]?.ask?.act === 'remember'))).not.toContain('temporary');
  await press('Save search');
  expect(call).toHaveBeenCalledWith('notebook', {
    ask: { act: 'remember', book: 'chosen', searches: ['deadline', 'temporary'] },
  });
  await press('Remove saved search for deadline');
  expect(call).toHaveBeenCalledWith('notebook', { ask: { act: 'remember', book: 'chosen', searches: ['temporary'] } });
});

it('reopens the daily page instead of creating duplicates and supports explicit saved searches', async () => {
  await setup();
  await press('Insert');
  await press('Daily page');
  expect(wrapper.get<HTMLInputElement>('[aria-label="Title"]').element.value).toBe(today());
  const query = wrapper.get<HTMLInputElement>('[aria-label="Search notes"]');
  await query.setValue('chapter');
  await press('Save search');
  await query.setValue('tea');
  await press('Search for chapter');
  expect(query.element.value).toBe('chapter');
  await press('Remove saved search for chapter');
  expect(wrapper.find('[aria-label="Search for chapter"]').exists()).toBe(false);
});
it('filters board tasks by the tags and groups of the originating notes', async () => {
  await setup();
  await press('Board');
  expect(wrapper.find('[aria-label="Prepare tea"]').exists()).toBe(true);
  await wrapper.get('[aria-label="Task folder"]').setValue('Work');
  expect(wrapper.find('[aria-label="Prepare tea"]').exists()).toBe(false);
  expect(wrapper.find('[aria-label="Read the chapter"]').exists()).toBe(true);
  await wrapper.get('[aria-label="Task folder"]').setValue('');
  await wrapper.get('[aria-label="Task tag"]').setValue('home');
  expect(wrapper.find('[aria-label="Read the chapter"]').exists()).toBe(false);
  expect(wrapper.find('[aria-label="Prepare tea"]').exists()).toBe(true);
});
it('previews imported notes, skipped items and pictures, then asks explicitly before import and before undo', async () => {
  const real = call.getMockImplementation()!;
  const inside: { name: string; handle: string }[] = [];
  call.mockImplementation(async (name, args) => {
    if (name === 'pickFiles') return [{ name: 'Notes.zip', handle: 'opaque' }];
    if (name === 'pickInputFolder') {
      expect(args.only).toEqual(expect.arrayContaining(['docx', 'enex', 'json', 'zip']));
      if (!inside.length) throw new AppError({ code: 'unsupportedFormat', what: '' });
      return inside;
    }
    const act = args?.ask?.act;
    if (act === 'previewImport')
      return {
        token: 'preview',
        notes: [{ title: 'Project', pictures: 2, tags: ['Draft'], modified: 1700000000000, links: 1 }],
        skipped: ['Broken note'],
      };
    if (act === 'import') return { token: 'batch', count: 1 };
    if (act === 'undoImport') return 1;
    return real(name, args);
  });
  await setup();
  await press('File');
  await press('Import notes…');
  for (const kind of ['Word', 'Excel', 'PowerPoint', 'PDF', 'HTML', 'text', 'CSV', 'Markdown', 'Notion', 'Keep', 'ENEX', 'ZIP'])
    expect(wrapper.get('[role="dialog"]').text()).toContain(kind);
  await press('Choose files');
  expect(wrapper.get('[role="dialog"]').text()).toContain('Project');
  await press('Cancel');
  await press('File');
  await press('Import notes…');
  await press('Choose a folder');
  expect(wrapper.get('[role="alert"]').text()).toContain('no files that can become notes');
  inside.push({ name: 'Tea.DOCX', handle: 'tea' });
  await press('Choose a folder');
  expect(call).toHaveBeenCalledWith('notebook', { ask: { act: 'previewImport', handles: ['tea'] } });
  expect(wrapper.get('[role="dialog"]').text()).toContain('Broken note');
  expect(wrapper.get('[role="dialog"]').text()).toContain('2 pictures');
  expect(call).not.toHaveBeenCalledWith('notebook', { ask: { act: 'import', token: 'preview' } });
  await press('Import 1 note');
  expect(call).toHaveBeenCalledWith('notebook', { ask: { act: 'import', token: 'preview' } });
  await press('Undo import');
  expect(call).not.toHaveBeenCalledWith('notebook', { ask: { act: 'undoImport', token: 'batch' } });
  await press('Remove imported notes');
  expect(call).toHaveBeenCalledWith('notebook', { ask: { act: 'undoImport', token: 'batch' } });
});
it('says what was left out when dropped files become notes of their own', async () => {
  const real = call.getMockImplementation()!;
  let made = 1;
  call.mockImplementation(async (name, args) => {
    const act = args?.ask?.act;
    if (act === 'previewImport')
      return { token: 't', notes: Array(made).fill({ title: 'Tea' }), skipped: ['Old.docx: This file is damaged.', 'x.bin'] };
    if (act === 'import') return { token: 'batch', count: made };
    return real(name, args);
  });
  await setup();
  const drop = async () => {
    dropped.value!(['Tea.txt', 'Old.docx'].map((n) => ({ name: n, handle: n, bytes: 1 }) as unknown as OpenedFile));
    await flushPromises();
    const each = [...document.querySelectorAll<HTMLElement>('[role="dialog"] button')].find((b) =>
      b.textContent!.startsWith('One note for each file'),
    )!;
    each.click();
    await flushPromises();
  };
  await drop();
  expect(wrapper.text()).toContain('Added 1 note.');
  expect(wrapper.text()).toContain('Left out: Old.docx: This file is damaged. x.bin.');
  made = 0;
  call.mockClear();
  await drop();
  expect(wrapper.text()).toContain('No note was added. Old.docx: This file is damaged. x.bin.');
  expect(call).not.toHaveBeenCalledWith('notebook', { ask: { act: 'import', token: 't' } });
});
it('previews history without writing and restores an older body using the live revision', async () => {
  const real = call.getMockImplementation()!;
  call.mockImplementation(async (name, args) => {
    const ask = args?.ask;
    if (ask?.act === 'versions') return [{ key: 'old', title: 'Earlier title', modified: 1700000000000 }];
    if (ask?.act === 'readVersion') return { ...notes[0], id: 'a', text: 'Earlier version', revision: 'earlier' };
    return real(name, args);
  });
  await setup();
  const current = notes[0]!;
  await press('File');
  await press('Version history');
  expect(wrapper.get('[role="dialog"]').text()).toContain('Earlier version');
  expect(notes[0]).toBe(current);
  await press('Restore this version');
  expect(call).toHaveBeenCalledWith('notebook', {
    ask: { act: 'save', note: expect.objectContaining({ id: current.id, revision: current.revision, text: 'Earlier version' }) },
  });
  expect(wrapper.get('textarea').element).toHaveProperty('value', 'Earlier version');
});
it('undoes then redoes a board move and refuses to redo over a changed file', async () => {
  await setup();
  await press('Board');
  await wrapper.get('[aria-label="Read the chapter"]').trigger('keydown', { key: 'ArrowRight' });
  await flushPromises();
  expect(notes[0]!.text).toContain('@doing');
  await press('Undo task change');
  expect(notes[0]!.text).not.toContain('@doing');
  await press('Redo task change');
  expect(notes[0]!.text).toContain('@doing');
  await press('Undo task change');
  notes[0] = { ...notes[0]!, revision: 'outside', text: 'Keep my changes' };
  await press('Redo task change');
  expect(notes[0]!.text).toBe('Keep my changes');
  expect(wrapper.text()).toContain('This note has changed');
});
it('keeps imported tag names and offers an explicit choice for a pasted table', async () => {
  notes[0] = { ...notes[0]!, tags: ['North, west', 'test'] };
  await setup();
  await press('Organize note');
  await wrapper.get('[role="dialog"] input').setValue('Learning');
  await wrapper.get('[role="dialog"] form').trigger('submit');
  await flushPromises();
  expect(notes[0]!.tags).toEqual(['North, west', 'test', 'folder/Learning']);
  const text = 'Name\tAge\nSky\t7';
  await wrapper.get('textarea').trigger('paste', { clipboardData: { files: [], getData: () => text } });
  await flushPromises();
  expect(wrapper.get('[role="dialog"]').text()).toContain('Paste as a table');
  await press('Paste as text');
  expect(wrapper.get<HTMLTextAreaElement>('textarea').element.value).toContain(text);
});
