import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { NoteFile } from '@/bindings/NoteFile';
import { unsaved } from '@/lib/store';
import { today } from '@/notes/board/tasks';
import NotesView from '@/views/NotesView.vue';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (original) => ({ ...(await original<typeof import('@/lib/bridge')>()), call }));

const daily: NoteFile = {
  id: 'today',
  title: today(),
  revision: 'r7',
  pinned: true,
  modified: 1,
  tags: ['journal'],
  links: [],
  text: '## Notes\n\nEarlier today.',
};
const saved: NoteFile[] = [];
let w: VueWrapper,
  reject = false;
let notes: NoteFile[] = [];
beforeEach(() => {
  // These tests write into the source. What the finished look does is in notes-finished.test.ts.
  localStorage.setItem('quirehut-studio-layout', JSON.stringify({ 'notes.source': true }));
  reject = false;
  saved.length = 0;
  notes = [];
  let serial = 0;
  call.mockImplementation(async (name, { ask }) => {
    if (name === 'pickFiles') return [{ handle: 'img' }];
    if (name === 'recognise')
      return {
        words: [
          { text: 'Found', line: 1, block: 0, space: true },
          { text: 'it', line: 1, block: 0 },
        ],
      };
    if (name === 'markdown') {
      const frame = { state: { lineEnd: '\n' }, parts: [], headings: [], diagnostics: [], meta: [] };
      if (ask.act === 'new') return { session: String(++serial), text: ask.text, frame };
      if (ask.act === 'wish') return { answer: { type: 'frame', data: frame } };
      return;
    }
    if (name === 'notebook') {
      if (ask.act === 'list') return { notes: notes.map((n) => ({ ...n, text: n.text.slice(0, 5) })), deleted: [] };
      if (ask.act === 'read') return notes.find((n) => n.id === ask.id);
      if (ask.act === 'save') {
        if (reject) throw new Error('test');
        saved.push(ask.note);
        const result = { ...ask.note, id: ask.note.id || 'created', revision: 'new' };
        notes = [result, ...notes.filter((n) => n.id !== result.id)];
        return result;
      }
    }
    return [];
  });
});
afterEach(async () => {
  w?.unmount();
  await flushPromises();
  vi.resetAllMocks();
});
const setup = (quick = true) =>
  (w = mount(NotesView, { attachTo: document.body, props: { id: 'tray-notes', quick, routeSerial: 1 } }));
const draft = () => w.get<HTMLTextAreaElement>('[aria-label="Quick note text"]');
const press = async (label: string) => {
  const button = w.findAll('button').find((b) => b.text().trim() === label);
  expect(button, label).toBeDefined();
  await button!.trigger('click');
  await flushPromises();
};
it('puts the cursor in the tray draft immediately, refocuses on repeated tray actions and saves on Escape', async () => {
  setup();
  expect(document.activeElement).toBe(draft().element);
  await draft().setValue('Bring forms');
  expect(unsaved.get('tray-notes')?.()).toBe(true);
  await w.setProps({ routeSerial: 2 });
  await flushPromises();
  expect(draft().element.value).toBe('Bring forms');
  await draft().trigger('keydown', { key: 'Escape' });
  await flushPromises();
  expect(saved).toHaveLength(1);
  expect(saved[0]).toMatchObject({ id: '', text: 'Bring forms' });
  expect(w.find('[aria-label="Quick note text"]').exists()).toBe(false);
  expect(unsaved.get('tray-notes')?.()).toBe(false);
});
it('keeps unsaved text on a refused write then appends to the latest daily page, preserving prior text and links', async () => {
  notes = [daily];
  setup();
  await flushPromises();
  await draft().setValue('Check the delivery.');
  reject = true;
  await press('Add to today');
  expect(draft().element.value).toBe('Check the delivery.');
  expect(unsaved.get('tray-notes')?.()).toBe(true);
  reject = false;
  await press('Add to today');
  expect(saved).toEqual([{ ...daily, text: daily.text + '\n\nCheck the delivery.' }]);
});
it('opens from an existing tab, saves the editor first and makes a separate daily note', async () => {
  notes = [{ ...daily, title: 'Meeting' }];
  setup(false);
  await flushPromises();
  await w.get('textarea').setValue('Keep my earlier draft');
  await w.setProps({ quick: true, routeSerial: 2 });
  await flushPromises();
  await draft().setValue('Plan');
  await press('Add to today');
  expect(saved[0]?.text).toBe('Keep my earlier draft');
  expect(saved[1]).toMatchObject({ id: '', title: today() });
  expect(saved[1]?.text).toContain('Plan');
});
it('inserts a pasted spreadsheet as Markdown and inserts text from a chosen picture', async () => {
  setup();
  await flushPromises();
  await draft().trigger('paste', { clipboardData: { files: [], getData: () => 'Name\tAge\nSky\t7' } });
  await flushPromises();
  expect(draft().element.value).toContain('| Name');
  expect(draft().element.value).toContain('Sky');
  await press('Text from picture');
  expect(draft().element.value).toContain('Found it');
  expect(call).toHaveBeenCalledWith('recognise', expect.objectContaining({ handle: 'img', page: 0 }));
});
it('preserves the first draft if choosing a notebook folder is cancelled', async () => {
  const send = call.getMockImplementation()!;
  let chosen = false;
  call.mockImplementation(async (name, args) => {
    if (name === 'notebook' && args.ask.act === 'list' && !chosen) return null;
    if (name === 'notebook' && args.ask.act === 'choose') {
      if (!chosen) {
        chosen = true;
        return null;
      }
      return { notes: [], deleted: [] };
    }
    return send(name, args);
  });
  setup();
  await flushPromises();
  await draft().setValue('My first note');
  await draft().trigger('keydown', { key: 'Escape' });
  await flushPromises();
  expect(draft().element.value).toBe('My first note');
  expect(saved).toHaveLength(0);
  await draft().trigger('keydown', { key: 'Enter', metaKey: true });
  await flushPromises();
  expect(saved[0]?.text).toBe('My first note');
});
it('keeps pasted pictures under the notebook assets folder and leaves malformed tables to normal paste', async () => {
  const send = call.getMockImplementation()!;
  call.mockImplementation((name, args) => {
    if (name === 'notebook' && args.ask.act === 'asset') return Promise.resolve('assets/captured.png');
    return send(name, args);
  });
  setup();
  await flushPromises();
  await draft().trigger('paste', { clipboardData: { files: [], getData: () => 'Name\tAge\nSky\t7\tclass' } });
  await flushPromises();
  expect(draft().element.value).toBe('');
  await draft().trigger('paste', { clipboardData: { files: [new File(['test'], 'private-name.png', { type: 'image/png' })] } });
  await vi.waitFor(() => expect(draft().element.value).toBe('![Picture](assets/captured.png)'));
  await draft().trigger('keydown', { key: 'Escape' });
  await flushPromises();
  expect(saved[0]?.text).toBe('![Picture](assets/captured.png)');
});
