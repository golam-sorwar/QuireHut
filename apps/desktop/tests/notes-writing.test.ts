import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MarkdownAsk } from '@/bindings/MarkdownAsk';
import type { NotebookAsk } from '@/bindings/NotebookAsk';
import type { NoteFile } from '@/bindings/NoteFile';
import { unsaved } from '@/lib/store';
import NotesView from '@/views/NotesView.vue';
import FinishedText from '@/notes/write/FinishedText.vue';

/** What a person relies on while writing, in the view that opens by itself. */
const send = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (original) => ({ ...(await original<typeof import('@/lib/bridge')>()), call: send }));

const frame = { state: { lineEnd: '\n' }, parts: [], headings: [], diagnostics: [], meta: [] };
const make = (id: string, title: string, text: string, more: Partial<NoteFile> = {}): NoteFile => ({
  id: id.repeat(32),
  title,
  text,
  tags: [],
  links: [],
  pinned: false,
  modified: 1,
  revision: id + '0',
  ...more,
});
let files: Map<string, NoteFile>,
  relinks: { id: string; from: string; to: string }[],
  count: number,
  trouble: string | undefined,
  app: VueWrapper;
function notebook(ask: NotebookAsk): unknown {
  if (ask.act === 'list' || ask.act === 'choose') return { notes: [...files.values()], deleted: [] };
  if (ask.act === 'preferences') return { book: 'b', searches: [], lastNote: 'a'.repeat(32) };
  if (ask.act === 'read') {
    const found = files.get(ask.id);
    if (!found) throw { code: 'inputChanged' };
    return { ...found };
  }
  if (ask.act === 'save') {
    if (trouble) throw { code: trouble };
    const { note } = ask;
    if (note.id && files.get(note.id)?.revision !== note.revision) throw { code: 'inputChanged' };
    let id = note.id || String(++count).padStart(32, '0');
    if (note.revision.startsWith('import-')) {
      files.delete(id);
      id = 'f'.repeat(32);
    }
    const saved = { ...note, id, revision: 'r' + ++count };
    files.set(id, saved);
    return saved;
  }
  if (ask.act === 'delete') return files.delete(ask.id);
  if (ask.act === 'relink') {
    relinks.push({ id: ask.id, from: ask.from, to: ask.to });
    return { changed: [], failed: 0 };
  }
  if (ask.act === 'asset') return 'assets/img-1.png';
}
beforeEach(() => {
  vi.stubGlobal(
    'DOMRect',
    class {
      constructor(
        public left = 0,
        public top = 0,
        public width = 0,
        public height = 0,
      ) {}
    },
  );
  localStorage.clear();
  files = new Map(
    [make('a', 'One', 'First [[Two]] and [[One]].\n'), make('b', 'Two', 'Second\n')].map((n) => [n.id, n] as const),
  );
  relinks = [];
  count = 0;
  trouble = undefined;
  send.mockImplementation(async (name: string, { ask }: { ask: MarkdownAsk | NotebookAsk }) => {
    if (name === 'reminders') return [];
    if (name === 'notebook') return notebook(ask as NotebookAsk);
    const own = ask as MarkdownAsk;
    if (own.act === 'new') return { session: 's' + ++count, text: own.text, frame };
    if (own.act === 'wish') return { answer: { type: 'frame', data: frame }, saved: false };
  });
});
afterEach(async () => {
  app.unmount();
  await flushPromises();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});
async function ready() {
  await vi.waitFor(() => {
    expect(app.get('.regions').attributes('aria-busy')).not.toBe('true');
    expect(app.find('[aria-label="Note text"]').exists()).toBe(true);
  });
}
async function open(extra = {}) {
  app = mount(NotesView, { props: { id: 'notes', ...extra }, attachTo: document.body });
  await ready();
}
const page = () => app.get<HTMLElement>('[aria-label="Note text"]');
/** Writes at the end of the note. */
function type(data: string) {
  const el = page().element;
  el.focus();
  el.dispatchEvent(new KeyboardEvent('keydown', { key: 'End', ctrlKey: true, bubbles: true, cancelable: true }));
  el.dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertText', data, bubbles: true, cancelable: true }));
}
const title = () => app.get<HTMLInputElement>('input[aria-label="Title"]');
const save = async (done = true) => {
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 's', ctrlKey: true, bubbles: true, cancelable: true }));
  await flushPromises();
  if (!done) return;
  await vi.waitFor(() => {
    const said = app.text();
    expect(
      unsaved.get('notes')?.() === false ||
        said.includes('Your draft is still here') ||
        said.includes('This note was changed in another program'),
    ).toBe(true);
  });
};
const go = async (name: string) => {
  const row = app
    .findAll('button, [role="option"]')
    .find((b) => b.text().startsWith(name) && b.text().length > 3 && !b.attributes('data-title'));
  await row!.trigger('click');
  await ready();
};
const file = (id: string) => files.get(id.repeat(32))!;

describe('writing in the finished look', () => {
  it('is what a note opens in', async () => {
    await open();
    expect(page().attributes('contenteditable')).toBe('true');
    expect(app.find('textarea[aria-label="Note text"], .source textarea').exists()).toBe(false);
  });
  it('saves by itself a moment after the last letter', async () => {
    await open();
    vi.useFakeTimers();
    type('x');
    expect(unsaved.get('notes')!()).toBe(true);
    expect(file('a').text).not.toContain('x');
    await vi.advanceTimersByTimeAsync(450);
    expect(file('a').text).toBe('First [[Two]] and [[One]].\n\nx');
    expect(unsaved.get('notes')!()).toBe(false);
  });
  it('writes the last letters into the note they were typed in before another one opens', async () => {
    await open();
    type('late');
    await go('Two');
    expect(file('a').text).toContain('late');
    expect(file('b').text).toBe('Second\n');
    expect(title().element.value).toBe('Two');
    expect(page().text()).toContain('Second');
  });
  it('keeps the draft and says so when the disk is full, and saves it later', async () => {
    await open();
    trouble = 'diskFull';
    type('kept');
    await save();
    expect(app.text()).toContain('Your draft is still here');
    expect(page().text()).toContain('kept');
    await go('Two');
    expect(title().element.value).toBe('One');
    trouble = undefined;
    await save();
    expect(file('a').text).toContain('kept');
    expect(app.text()).not.toContain('Your draft is still here');
  });
  it('keeps letters that are typed while a save is still running', async () => {
    await open();
    const before = send.getMockImplementation()!;
    let finish = () => {};
    send.mockImplementation(async (name: string, arg: { ask: NotebookAsk }) => {
      const result = await before(name, arg);
      if (name === 'notebook' && arg.ask.act === 'save') await new Promise<void>((ok) => (finish = ok));
      return result;
    });
    type('1');
    await save(false);
    type('2');
    send.mockImplementation(before);
    finish();
    await flushPromises();
    await save();
    expect(file('a').text).toMatch(/12$/);
    expect(app.text()).not.toContain('changed in another program');
  });
  it('shows both texts when another program changed the note, and loses neither', async () => {
    await open();
    type('mine');
    files.set('a'.repeat(32), { ...file('a'), text: 'Theirs', revision: 'other' });
    await save();
    expect(file('a').text).toBe('Theirs');
    expect(app.text()).toContain('This note was changed in another program');
    expect(page().text()).toContain('mine');
  });
  it('goes on in the same file when a note of another program gets its own id', async () => {
    const place = 'c'.repeat(32);
    files = new Map([
      [place, make('c', 'One', 'First', { revision: 'import-1' })],
      ['b'.repeat(32), make('b', 'Two', '', { links: [JSON.stringify({ version: 1, note: place, alias: 'One' })] })],
    ]);
    await open();
    const row = app.get<HTMLElement>('.inbox .entry').element;
    type('1');
    await save();
    // Its row stays, and with it the keyboard of a person who is in the list.
    expect(app.get('.inbox .entry').element).toBe(row);
    type('2');
    await save();
    expect([...files.keys()].sort()).toEqual(['b'.repeat(32), 'f'.repeat(32)]);
    expect(file('f').text).toMatch(/12$/);
    expect(app.text()).not.toContain('Saved a copy');
    // The list shows it once.
    expect(app.findAll('button, [role="option"]').filter((b) => b.text().startsWith('One'))).toHaveLength(1);
  });
});

describe('a new note', () => {
  const list = () => app.findAll('.inbox .entry').map((b) => b.attributes('aria-label'));
  const clear = async () => {
    const el = page().element;
    el.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', ctrlKey: true, bubbles: true, cancelable: true }));
    el.dispatchEvent(new InputEvent('beforeinput', { inputType: 'deleteContentBackward', bubbles: true, cancelable: true }));
    await flushPromises();
  };
  it('takes its title from the first line until a person writes another one', async () => {
    await open();
    await go('New note');
    type('# Shopping for **Friday**');
    await save();
    expect(title().element.value).toBe('Shopping for Friday');
    type('\nMilk');
    await save();
    expect(title().element.value).toBe('Shopping for Friday');
    await title().setValue('Party');
    type(' and bread');
    await save();
    expect(title().element.value).toBe('Party');
    await vi.waitFor(() =>
      expect([...files.values()].at(-1)).toMatchObject({ title: 'Party', text: '# Shopping for **Friday**\nMilk and bread' }),
    );
    // Without a title of its own it goes by its first line again.
    await title().setValue('');
    await save();
    expect(title().element.value).toBe('Shopping for Friday');
  });
  it('leaves the title of a note alone that was there before', async () => {
    files.set('a'.repeat(32), make('a', '', 'First'));
    await open();
    type(' words');
    await save();
    expect(file('a').title).toBe('');
  });
  it('is not kept when nobody wrote in it', async () => {
    await open();
    await go('New note');
    type('x');
    await save();
    expect(list()).toHaveLength(3);
    await clear();
    await save();
    await go('Two');
    expect(list()).toEqual(['One', 'Two']);
    expect(files.size).toBe(2);
  });
});

describe('the keyboard in the finished look', () => {
  const press = async (key: string, more: KeyboardEventInit = {}) => {
    const e = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...more });
    page().element.dispatchEvent(e);
    await flushPromises();
    return e.defaultPrevented;
  };
  const write = async (words: string) => {
    for (const c of words)
      page().element.dispatchEvent(
        new InputEvent('beforeinput', { inputType: 'insertText', data: c, bubbles: true, cancelable: true }),
      );
    await flushPromises();
  };
  /** The cursor is in the text, and the page was drawn once since. */
  const focus = async () => {
    page().element.focus();
    await new Promise((ok) => requestAnimationFrame(ok));
    await flushPromises();
  };
  const said = () => app.get('article > .sr[role="status"]').text();
  const menu = () => document.querySelector('.insert-menu');
  const chosen = () => menu()?.querySelector('[aria-selected="true"]')?.textContent;
  const text = (s: string) => files.set('a'.repeat(32), { ...file('a'), text: s });

  it('ticks a task and opens it again without leaving the line', async () => {
    text('Words\n- [ ] Bins 2099-01-05 @weekly');
    await open();
    type('!');
    expect(await press('Enter', { ctrlKey: true })).toBe(true);
    await save();
    expect(file('a').text).toBe('Words\n- [x] Bins 2099-01-05 @weekly!');
    expect(said()).toBe('Done: Bins 2099-01-05 @weekly!');
    page().element.dispatchEvent(
      new InputEvent('beforeinput', { inputType: 'deleteContentBackward', bubbles: true, cancelable: true }),
    );
    await press('Enter', { ctrlKey: true });
    expect(said()).toContain('Open again');
    await press('Enter', { ctrlKey: true });
    await write('.');
    await save();
    expect(file('a').text).toBe('Words\n- [x] Bins 2099-01-05 @weekly.\n- [ ] Bins 2099-01-12 @weekly');
  });
  it('gives a task that repeats its next date when its box is clicked', async () => {
    text('- [ ] Bins 2099-01-05 @weekly\n- [ ] x');
    await open();
    await vi.waitFor(() => expect(app.get('.task input').element.isConnected).toBe(true));
    await app.get('.task input').trigger('click');
    await save();
    expect(file('a').text).toBe('- [x] Bins 2099-01-05 @weekly\n- [ ] Bins 2099-01-12 @weekly\n- [ ] x');
  });
  it('does nothing with the key on a line without a box', async () => {
    text('```\n- [ ] no');
    await open();
    type('t');
    expect(await press('Enter', { ctrlKey: true })).toBe(false);
  });
  it('opens the list of "/" only where nothing else is written in the line', async () => {
    text('');
    await open();
    await focus();
    await write('speed 80 km /h');
    expect(menu()).toBeNull();
    text('- ');
    app.unmount();
    await open();
    await focus();
    type('/');
    await flushPromises();
    expect(menu()).not.toBeNull();
  });
  it('tells which choice of the list is meant, and does not follow a resting mouse', async () => {
    text('');
    await open();
    await focus();
    await write('/');
    const field = page().element,
      first = chosen();
    const active = () => document.getElementById(field.getAttribute('aria-activedescendant')!)?.textContent;
    expect(document.getElementById(field.getAttribute('aria-controls')!)).toBe(menu());
    expect(active()).toBe(first);
    const third = menu()!.querySelectorAll('[role="option"]')[2]!;
    const over = async (x: number) => {
      for (const kind of ['pointerover', 'pointerenter', 'pointermove'])
        third.dispatchEvent(new MouseEvent(kind, { clientX: x, clientY: 5, bubbles: kind !== 'pointerenter' }));
      await flushPromises();
    };
    await over(5);
    await over(5);
    expect(chosen()).toBe(first);
    await over(6);
    expect(chosen()).toBe(third.textContent);
    expect(active()).toBe(third.textContent);
    await press('ArrowDown');
    expect(active()).toBe(chosen());
    await press('Escape');
    expect(menu()).toBeNull();
    expect(field.hasAttribute('aria-activedescendant')).toBe(false);
  });
  it('copies formatted words whole', async () => {
    text('a **bold**');
    await open();
    page().element.focus();
    await press('End', { ctrlKey: true, shiftKey: true });
    const words = document.createTreeWalker(page().element, NodeFilter.SHOW_TEXT);
    const [first, bold] = [words.nextNode()!, words.nextNode()!];
    document.getSelection()!.setBaseAndExtent(first, 0, bold, 2);
    document.dispatchEvent(new Event('selectionchange'));
    const kept: Record<string, string> = {};
    const e = Object.assign(new Event('copy', { bubbles: true, cancelable: true }), {
      clipboardData: { setData: (kind: string, words: string) => (kept[kind] = words) },
    });
    page().element.dispatchEvent(e);
    expect(kept['text/plain']).toBe('a **bo**');
  });
});

describe('links after a new title', () => {
  function withNames() {
    const original = send.getMockImplementation()!;
    send.mockImplementation(async (name, args) => {
      const ask = args.ask;
      if (name === 'notebook' && ['list', 'search'].includes(ask.act)) {
        const notes = [...files.values()];
        return {
          notes,
          deleted: [],
          fileNames: Object.fromEntries(notes.map((n) => [n.id, n.title === 'One' ? 'First draft.md' : `${n.title}.md`])),
        };
      }
      if (name === 'notebook' && ask.act === 'readMany') return ask.ids.map((id: string) => ({ ...files.get(id) }));
      return original(name, args);
    });
    file('a').text = 'First';
    file('b').text =
      '[**Read**](./First%20draft.md#part "Title") [[One#Part|see]]\r\n`[skip](First%20draft.md)`\r\n~~~\r\n[[One]]\r\n~~~';
  }
  const rename = async (to: string) => {
    title().element.focus();
    title().element.value = to;
    await title().trigger('input');
    await flushPromises();
  };
  it('opens an encoded relative link with the keyboard and keeps the address editable', async () => {
    withNames();
    file('a').text = '[Read](./%54wo.md)';
    await open();
    page().element.focus();
    await page().trigger('keydown', { key: 'Home', ctrlKey: true });
    await new Promise((r) => requestAnimationFrame(r));
    await page().trigger('keydown', { key: 'k', ctrlKey: true });
    await flushPromises();
    const controls = document.querySelector('[aria-label="Link"]')!;
    expect(controls.querySelector('[aria-label="Change the link"]')).toBeTruthy();
    const enter = [...controls.querySelectorAll('button')].find((b) => b.textContent?.includes('Open'));
    expect(enter).toBeDefined();
    enter!.click();
    await flushPromises();
    expect(title().element.value).toBe('Two');
  });
  it('shows mentions separately from incoming links and jumps to the surrounding heading', async () => {
    withNames();
    file('b').text = 'First line\n\n## Week\n\nRead [[One]] here.\n\nOne again. `One`\n~~~\nOne\n~~~';
    await open();
    await app.get('[aria-label="Backlinks and mentions"]').trigger('click');
    await flushPromises();
    const dialog = app.get('[role=dialog]');
    expect(dialog.get('[aria-label="Unlinked mentions"]').findAll('button')).toHaveLength(1);
    const link = dialog.get('[aria-label="Backlinks"] button');
    expect(link.text()).toContain('Read [[One]] here.');
    expect(link.text()).toContain('Week');
    await link.trigger('click');
    await flushPromises();
    expect(title().element.value).toBe('Two');
    // The finished editor hides the heading signs.
    expect(app.getComponent(FinishedText).props('desk').selection.value.start).toBe(file('b').text.indexOf('Week'));
    expect(app.find('[role=dialog]').exists()).toBe(false);
  });
  it('refuses to rewrite an ambiguous title or a reused file name', async () => {
    withNames();
    files.set('c'.repeat(32), make('c', 'One', 'Other'));
    await open();
    await rename('Final');
    await title().trigger('change');
    await flushPromises();
    expect(app.get('[role=dialog]').text()).toContain('more than one');
    expect(app.find('[role=dialog] .primary').exists()).toBe(false);
    expect(file('b').text).toContain('[[One#Part|see]]');
  });
  it('previews the actual file name and wiki title before repairing relative links', async () => {
    withNames();
    const original = file('b').text;
    await open();
    await rename('Final draft');
    await title().trigger('change');
    await flushPromises();
    expect(app.get('[role=dialog]').text()).toContain('Final%20draft.md');
    expect(file('b').text).toBe(original);
    await app.get('[role=dialog] .primary').trigger('click');
    await flushPromises();
    expect(file('b').text).toBe(original.replace('First%20draft.md', 'Final%20draft.md').replace('[[One#', '[[Final draft#'));
    expect(relinks).toEqual([]);
  });
  it('keeps link sources unchanged after dismissing the rename preview', async () => {
    withNames();
    const original = file('b').text;
    await open();
    await rename('Final');
    await title().trigger('change');
    await flushPromises();
    await app.get('[role=dialog]').trigger('keydown', { key: 'Escape' });
    await flushPromises();
    expect(app.find('[role=dialog]').exists()).toBe(false);
    expect(file('b').text).toBe(original);
    expect(file('a').title).toBe('Final');
  });
  it('leaves an outside change intact when accepting a link preview', async () => {
    withNames();
    await open();
    await rename('Final');
    await title().trigger('change');
    await flushPromises();
    file('b').text = 'Outside text';
    file('b').revision = 'newer';
    send.mockClear();
    await app.get('[role=dialog] .primary').trigger('click');
    await flushPromises();
    expect(file('b').text).toBe('Outside text');
    expect(send.mock.calls.some(([, args]) => args.ask?.act === 'save')).toBe(false);
    expect(app.text()).toContain('could not be changed');
  });
  it('follow when the title is left, also those of the note to itself', async () => {
    await open();
    await rename('Un');
    await rename('Uno');
    expect(relinks).toEqual([]);
    await title().trigger('change');
    await vi.waitFor(() => expect(relinks).toEqual([{ id: 'a'.repeat(32), from: 'One', to: 'Uno' }]));
    expect(file('a')).toMatchObject({ title: 'Uno', text: 'First [[Two]] and [[Uno]].\n' });
  });
  it('follow with Ctrl+S while the cursor is still in the title', async () => {
    await open();
    await rename('Uno');
    await save();
    await vi.waitFor(() => expect(relinks).toEqual([{ id: 'a'.repeat(32), from: 'One', to: 'Uno' }]));
    await title().trigger('change');
    await flushPromises();
    expect(relinks).toHaveLength(1);
  });
  it('follow later when the note could not be saved at first', async () => {
    await open();
    trouble = 'diskFull';
    await rename('Uno');
    await title().trigger('change');
    await flushPromises();
    expect(relinks).toEqual([]);
    trouble = undefined;
    type('x');
    await vi.waitFor(() => expect(relinks).toEqual([{ id: 'a'.repeat(32), from: 'One', to: 'Uno' }]));
    expect(file('a').title).toBe('Uno');
  });
  it('follow after the next start when QuireHut was closed in the title', async () => {
    await open();
    await rename('Uno');
    expect(file('a').title).toBe('Uno');
    // Nothing of a sudden end reaches the page.
    const kept = localStorage.getItem('notes.relink')!;
    app.unmount();
    await flushPromises();
    relinks.length = 0;
    localStorage.setItem('notes.relink', kept);
    await open();
    await vi.waitFor(() => expect(relinks).toEqual([{ id: 'a'.repeat(32), from: 'One', to: 'Uno' }]));
    expect(file('a').text).toContain('[[Uno]]');
    expect(localStorage.getItem('notes.relink')).toBeNull();
  });
  it('stay with the first note when a copy gets the new title', async () => {
    await open();
    trouble = 'diskFull';
    await rename('Uno');
    trouble = undefined;
    const copy = app.findAll('button').find((b) => b.text() === 'Save as new note')!;
    await copy.trigger('click');
    await flushPromises();
    await save();
    expect(files.size).toBe(3);
    expect(file('a').title).toBe('One');
    expect(relinks).toEqual([]);
  });
});
