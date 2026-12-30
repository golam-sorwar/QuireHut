import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { h } from 'vue';
import type { MarkdownAsk } from '@/bindings/MarkdownAsk';
import type { NotebookAsk } from '@/bindings/NotebookAsk';
import type { NoteFile } from '@/bindings/NoteFile';
import MarkedText from '@/notes/list/MarkedText.vue';
import { factOf, glance, groupOf, ordered, tagTree, treeOf } from '@/notes/organize';
import NotesView from '@/views/NotesView.vue';
import { note } from './workspace-examples';

const send = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (original) => ({ ...(await original<typeof import('@/lib/bridge')>()), call: send }));

const make = (id: string, title: string, more: Partial<NoteFile> = {}): NoteFile => ({
  ...note,
  id: id.repeat(32),
  title,
  text: 'Words of ' + title,
  tags: [],
  pinned: false,
  links: [],
  revision: '1',
  modified: Date.now(),
  ...more,
});

describe('the order of notes', () => {
  it('sorts numbers in titles as numbers and shows the day a note changed', () => {
    const list = [make('a', 'Day 10'), make('b', 'day 9', { tags: ['folder/Z'] }), make('c', 'Alpha', { tags: ['folder/Y'] })];
    expect(ordered(list, 'Title').map((n) => n.title)).toEqual(['Alpha', 'day 9', 'Day 10']);
    expect(ordered(list, 'Folder').map((n) => n.title)).toEqual(['Day 10', 'Alpha', 'day 9']);
    const now = '2026-05-20',
      at = (days: number) => make('a', '', { modified: new Date(2026, 4, 20 - days, 12).getTime() });
    expect([0, 1, 5, 20, 60].map((d) => groupOf(at(d), 'Last changed', now)).slice(0, 4)).toEqual([
      'Today',
      'Yesterday',
      'Last 7 days',
      'Last 30 days',
    ]);
    expect(groupOf(at(60), 'Last changed', now)).toContain('2026');
  });
  it('shows folders in folders, also when the outer one has no note itself', () => {
    const tree = treeOf(
      new Map([
        ['Work/Plans', 2],
        ['Work-old', 1],
        ['Home', 1],
        ['Work/Plans/2026', 1],
      ]),
    );
    expect(tree.map((f) => [f.path, f.count, f.depth])).toEqual([
      ['Home', 1, 0],
      ['Work', 3, 0],
      ['Work/Plans', 3, 1],
      ['Work/Plans/2026', 1, 2],
      ['Work-old', 1, 0],
    ]);
  });
  it('keeps a very deep imported tag selectable without creating a row for every slash', () => {
    const path = 'Work/'.repeat(256) + 'Last';
    const tree = tagTree([make('a', 'Import', { tags: [path] })]);
    expect(tree.length).toBeLessThan(32);
    expect(tree[0]?.path).toBe('Work');
    expect(tree.at(-1)?.path).toBe(path);
  });
  // The same cases as in crates/broker/src/notebook/facts.rs, so that both lists agree.
  it.each([
    ['Trip', '# Trip\n![Picture](assets/a.png)\nSee [the ==map==](map.md) ~~now~~', 'See the map now'],
    ['Rain', '---\ntitle: Rain\n---\n\nVery wet', 'Very wet'],
    ['Way', 'by the [[Wall|old wall]] | [[Gate]] [[', 'by the old wall Gate'],
    ['Cut', 'a [link](never closed', 'a link'],
    ['Signs', '](x) one ]( [a', 'one'],
  ])('knows %s by its first words', (title, text, line) => expect(glance(title, text)).toBe(line));
  it('counts tasks and finds the first own picture', () => {
    const id = 'a'.repeat(32);
    expect(factOf(make('a', '', { text: `- [ ] one\n- [x] two\n![z](http://a.b/c.png)\n![z](assets/${id}.png)` }))).toEqual({
      open: 1,
      done: 1,
      picture: `assets/${id}.png`,
    });
  });
  it('marks what was searched for, whatever signs it has', () => {
    const marked = mount(MarkedText, { props: { text: 'Tea (green) and tea', query: 'TEA' } });
    expect(marked.findAll('mark').map((m) => m.text())).toEqual(['Tea', 'tea']);
    const signs = mount({ render: () => h('p', h(MarkedText, { text: '<b> (green', query: '(' })) });
    expect(signs.element.textContent).toBe('<b> (green');
    expect(signs.findAll('mark')).toHaveLength(1);
  });
});

describe('several notes', () => {
  let files: Map<string, NoteFile>, gone: Map<string, NoteFile>;
  const asked: NotebookAsk[] = [];
  let count = 0;
  const cleanup: (() => void)[] = [];
  const frame = { state: { lineEnd: '\n' }, parts: [], headings: [], diagnostics: [], meta: [] };
  function book(ask: NotebookAsk): unknown {
    asked.push(ask);
    if (ask.act === 'list' || ask.act === 'choose') return { notes: [...files.values()], deleted: [...gone.values()] };
    if (ask.act === 'read') return files.get(ask.id) ?? gone.get(ask.id);
    if (ask.act === 'save') {
      const old = files.get(ask.note.id);
      if (old && old.revision !== ask.note.revision) throw { code: 'inputChanged' };
      const next = { ...ask.note, id: ask.note.id || 'f'.repeat(32), revision: 'r' + ++count };
      files.set(next.id, next);
      return next;
    }
    if (ask.act === 'delete') {
      gone.set(ask.id, files.get(ask.id)!);
      files.delete(ask.id);
    } else if (ask.act === 'restore') {
      files.set(ask.id, gone.get(ask.id)!);
      gone.delete(ask.id);
    } else if (ask.act === 'relink') return { changed: [], failed: 0 };
  }
  beforeEach(() => {
    localStorage.setItem('quirehut-studio-layout', JSON.stringify({ 'notes.source': true }));
    files = new Map(['a', 'b', 'c', 'd'].map((id) => [id.repeat(32), make(id, 'Note ' + id, { tags: ['folder/Old', 'x'] })]));
    gone = new Map();
    asked.length = 0;
    send.mockImplementation(async (name: string, { ask }: { ask: MarkdownAsk | NotebookAsk }) => {
      if (name === 'notebook') return book(ask as NotebookAsk);
      const own = ask as MarkdownAsk;
      if (own.act === 'new') return { session: String(++count), text: own.text, frame };
      if (own.act === 'wish') return { answer: { type: 'frame', data: frame } };
    });
  });
  afterEach(async () => {
    cleanup.splice(0).forEach((close) => close());
    await flushPromises();
    vi.resetAllMocks();
  });
  async function setup() {
    const view = mount(NotesView, { props: { id: 'notes' }, attachTo: document.body });
    cleanup.push(() => view.unmount());
    await flushPromises();
    const button = (label: string) =>
      [...document.querySelectorAll('button')].find((b) => (b.getAttribute('aria-label') || b.textContent!.trim()) === label)!;
    const click = async (label: string, keys: MouseEventInit = {}) => {
      button(label).dispatchEvent(new MouseEvent('click', { bubbles: true, ...keys }));
      await flushPromises();
    };
    return { view, click, button };
  }
  it('keeps quick captures in To sort until tagged or filed, without touching the notes when browsing', async () => {
    files.set('a'.repeat(32), make('a', 'Capture', { pinned: true }));
    files.set('b'.repeat(32), make('b', 'Filed', { tags: ['folder/School'] }));
    files.set('c'.repeat(32), make('c', 'Tagged', { tags: ['School'] }));
    files.set('d'.repeat(32), make('d', '2026-03-15'));
    const { view, click, button } = await setup();
    expect(button('To sort')?.textContent).toContain('1');
    await click('To sort');
    expect(view.findAll('.entry').map((b) => b.attributes('aria-label'))).toEqual(['Capture']);
    expect(asked.some((a) => a.act === 'save')).toBe(false);
    await view.get('[aria-label="Tags"]').setValue('Sorted');
    await flushPromises();
    expect(view.findAll('.entry')).toHaveLength(0);
    expect(button('To sort').textContent).toContain('0');
  });
  it('counts a note once under each parent tag and does not include sibling prefixes or folders', async () => {
    files.set('a'.repeat(32), make('a', 'Trip', { tags: ['Work/Day', 'Work/Day/One', 'Work/Night'] }));
    files.set('b'.repeat(32), make('b', 'Travel', { tags: ['Work/Day/Two'] }));
    files.set('c'.repeat(32), make('c', 'Not work', { tags: ['Workshops', 'folder/Work/Day'] }));
    const { view, click } = await setup();
    const parent = view.findAll('button[aria-label="Work"]').find((b) => b.text() === 'Work2');
    expect(parent).toBeDefined();
    await parent!.trigger('click');
    expect(view.findAll('.entry').map((b) => b.attributes('aria-label'))).toEqual(['Trip', 'Travel']);
    await click('Work/Day/Two');
    expect(view.findAll('.entry').map((b) => b.attributes('aria-label'))).toEqual(['Travel']);
  });
  it('moves a range to a folder and back, and leaves the others alone', async () => {
    const { view, click, button } = await setup();
    await click('Note a', { ctrlKey: true });
    await click('Note c', { shiftKey: true });
    expect(view.text()).toContain('3 chosen');
    await click('Move to a folder, chosen notes');
    const field = document.querySelector<HTMLInputElement>('[role=dialog] input, dialog input')!;
    field.value = ' New / Plans ';
    field.dispatchEvent(new Event('input'));
    field.form!.dispatchEvent(new Event('submit', { cancelable: true }));
    await flushPromises();
    expect([...files.values()].map((n) => n.tags.join())).toEqual([
      'x,folder/New/Plans',
      'x,folder/New/Plans',
      'x,folder/New/Plans',
      'folder/Old,x',
    ]);
    expect(view.text()).toContain('Moved 3 notes.');
    expect(button('New')).toBeTruthy();
    await click('Undo');
    // The first button with this name belongs to the open note, so the one beside the message is used.
    view
      .findAll('.told button')
      .find((b) => b.text() === 'Undo')
      ?.trigger('click');
    await flushPromises();
    expect([...files.values()].every((n) => n.tags.join() === 'folder/Old,x')).toBe(true);
  });
  it('deletes several, counts one that changed meanwhile and can bring them back', async () => {
    const { view, click } = await setup();
    await click('Choose several notes');
    await click('Note b');
    await click('Note c');
    const was = book;
    send.mockImplementation(async (name: string, { ask }: { ask: NotebookAsk }) => {
      if (name === 'notebook' && ask.act === 'delete' && ask.id.startsWith('c')) throw { code: 'inputChanged' };
      return name === 'notebook' ? was(ask) : { session: '1', text: '', frame };
    });
    await click('Move to Deleted, chosen notes');
    expect(view.text()).toContain('1 note. 1 note could not be changed.');
    expect([...files.keys()].map((k) => k[0])).toEqual(['a', 'c', 'd']);
    await view
      .findAll('.told button')
      .find((b) => b.text() === 'Undo')!
      .trigger('click');
    await flushPromises();
    expect(files.size).toBe(4);
  });
  it('shows both versions when another program changed the open note, and keeps both texts', async () => {
    const { view, click } = await setup();
    const id = 'a'.repeat(32);
    const area = () => view.get('textarea').element;
    // A touched file with the same words is no conflict.
    files.set(id, { ...files.get(id)!, revision: 'touched' });
    await view.get('textarea').setValue('Mine');
    await vi.waitFor(() => expect(files.get(id)!.text).toBe('Mine'));
    files.set(id, { ...files.get(id)!, revision: 'outside', text: 'Theirs' });
    await view.get('textarea').setValue('Mine again');
    await vi.waitFor(() => expect(document.body.textContent).toContain('In the file now'));
    expect(files.get(id)!.text).toBe('Theirs');
    asked.length = 0;
    await click('Use the file');
    expect(area().value).toBe('Theirs');
    expect(files.get(id)!.text).toBe('Theirs');
    // The words from here were saved first, so that the history has them.
    expect(asked.flatMap((a) => (a.act === 'save' ? [a.note.text] : []))).toEqual(['Mine again', 'Theirs']);
    files.set(id, { ...files.get(id)!, revision: 'outside 2', text: 'Again theirs' });
    await view.get('textarea').setValue('Mine last');
    await vi.waitFor(() => expect(document.body.textContent).toContain('In the file now'));
    await click('Keep both as two notes');
    expect(files.get(id)!.text).toBe('Again theirs');
    expect(files.get('f'.repeat(32))!.text).toBe('Mine last');
  });
  it('shows what another program wrote when nothing here waits', async () => {
    const { view } = await setup();
    const id = 'a'.repeat(32);
    files.set(id, { ...files.get(id)!, revision: 'outside', text: 'New words' });
    window.dispatchEvent(new Event('focus'));
    await vi.waitFor(() => expect(view.get('textarea').element.value).toBe('New words'));
  });
  it('carries a new title into links once the title is left', async () => {
    const { view } = await setup();
    const title = view.get<HTMLInputElement>('input[aria-label="Title"]');
    title.element.focus();
    for (const words of ['Plan', 'Plan B']) {
      title.element.value = words;
      await title.trigger('input');
    }
    await flushPromises();
    expect(asked.some((a) => a.act === 'relink')).toBe(false);
    await title.trigger('change');
    await flushPromises();
    expect(asked.filter((a) => a.act === 'relink')).toEqual([
      { act: 'relink', id: 'a'.repeat(32), from: 'Note a', to: 'Plan B' },
    ]);
  });
});
