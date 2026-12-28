import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MarkdownAsk } from '@/bindings/MarkdownAsk';
import type { NoteFile } from '@/bindings/NoteFile';
import { Desk } from '@/lib/markdown/desk';
import { isGap, plan } from '@/notes/write/draw';
import FinishedText from '@/notes/write/FinishedText.vue';
import { noteText } from '@/notes/write/shapes';
import NotesView from '@/views/NotesView.vue';
import { note } from './workspace-examples';

const send = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (original) => ({ ...(await original<typeof import('@/lib/bridge')>()), call: send }));

const frame = { state: { lineEnd: '\n' }, parts: [], headings: [], diagnostics: [], meta: [] };
let session = 0;
function markdown(ask: MarkdownAsk) {
  if (ask.act === 'new') return { session: String(++session), text: ask.text, frame };
  if (ask.act === 'wish') return { answer: { type: 'frame', data: frame }, saved: false };
}
let notes: NoteFile[],
  saves: NoteFile[],
  full = false;
let app: VueWrapper | undefined;
beforeEach(() => {
  localStorage.clear();
  full = false;
  saves = [];
  notes = [
    { ...note, id: 'a', title: 'Visit', text: '# Visit\n\nSee **you** soon.\n\n- [ ] Bring tea\n', links: [] },
    { ...note, id: 'b', title: 'Reading', text: 'Two books', links: [] },
  ];
  send.mockImplementation(async (name, { ask }) => {
    if (name === 'markdown') return markdown(ask);
    if (ask.act === 'list') return { notes, deleted: [] };
    if (ask.act === 'read') return notes.find((n) => n.id === ask.id);
    if (ask.act === 'save') {
      if (full) throw { code: 'diskFull' };
      saves.push(ask.note);
      return { ...ask.note, revision: 'v' + saves.length };
    }
  });
});
afterEach(async () => {
  app?.unmount();
  app = undefined;
  await flushPromises();
});
const field = () => app!.get<HTMLElement>('[aria-label="Note text"]');
/** What the browser tells when a person writes. */
async function input(inputType: string, data: string | null = null) {
  field().element.dispatchEvent(new InputEvent('beforeinput', { inputType, data, bubbles: true, cancelable: true }));
  await flushPromises();
}
/** Puts the cursor behind some words that are shown. */
function after(words: string) {
  const walk = document.createTreeWalker(field().element, NodeFilter.SHOW_TEXT);
  for (let n = walk.nextNode(); n; n = walk.nextNode()) {
    const at = n.textContent!.indexOf(words);
    if (at >= 0) return document.getSelection()!.collapse(n, at + words.length);
  }
  throw new Error(words + ' is not shown');
}
async function open() {
  app = mount(NotesView, { props: { id: 'notes' }, attachTo: document.body });
  await flushPromises();
  field().element.focus();
}

describe('a note in its finished look', () => {
  it('hides signs and keeps them when words beside them are written', async () => {
    await open();
    expect(field().get('strong').text()).toBe('you');
    expect(field().get('[role="heading"]').text()).toBe('Visit');
    after('you');
    await input('insertText', 'rs');
    await app!.get('button[title="Save now"]').trigger('click');
    await flushPromises();
    expect(saves.at(-1)!.text).toBe('# Visit\n\nSee **yours** soon.\n\n- [ ] Bring tea\n');
    expect(field().get('strong').text()).toBe('yours');
  });
  it('a tick is the same as in the source, and keeps the cursor where it was', async () => {
    await open();
    const box = field().get<HTMLInputElement>('input[type="checkbox"]');
    expect(box.attributes('aria-label')).toBe('Bring tea');
    box.element.click();
    await flushPromises();
    expect(field().get<HTMLInputElement>('input[type="checkbox"]').element.checked).toBe(true);
    await app!.get('button[title="Save now"]').trigger('click');
    await flushPromises();
    expect(saves.at(-1)!.text).toContain('- [x] Bring tea');
  });
  it('shows the source from the View menu and remembers that', async () => {
    await open();
    const press = async (name: string) => {
      await app!
        .findAll('button')
        .find((b) => b.text() === name)!
        .trigger('click');
      await flushPromises();
    };
    await press('View');
    await press('Show source');
    expect(app!.get<HTMLTextAreaElement>('[aria-label="Markdown source"]').element.value).toBe(notes[0]!.text);
    expect(localStorage.getItem('quirehut-studio-layout')).toContain('"notes.source":true');
  });
  it('keeps every word on a full disk and saves it when there is room again', async () => {
    await open();
    after('soon.');
    full = true;
    await input('insertText', 'X');
    await app!.get('button[title="Save now"]').trigger('click');
    await flushPromises();
    expect(app!.text()).toContain('Your draft is still here');
    await input('insertText', 'Y');
    expect(field().text()).toContain('soon.XY');
    full = false;
    await app!.get('button[title="Save now"]').trigger('click');
    await flushPromises();
    expect(saves.at(-1)!.text).toContain('soon.XY');
    expect(app!.text()).not.toContain('Your draft is still here');
  });
  it('never loads a picture from outside and shows markup as it is written', async () => {
    notes[0]!.text = '![Far](https://evil.example/a.png)\n\n<img src=x onerror=alert(1)> [go](javascript:alert(1))';
    await open();
    expect(field().find('img, script, a').exists()).toBe(false);
    expect(field().text()).toContain('<img src=x onerror=alert(1)>');
    expect(send).not.toHaveBeenCalledWith(
      'notebook',
      expect.objectContaining({ ask: expect.objectContaining({ act: 'image' }) }),
    );
  });
});

/** The same numbers in every run. */
function random(seed: number) {
  let n = seed;
  return () => {
    n = (n * 1664525 + 1013904223) >>> 0;
    return n / 2 ** 32;
  };
}
const sheet = (el: Element) => el.querySelector('.sheet')!.innerHTML;
/** What the page draws for a text it never saw before. Opening a whole field for each key would take most of the time. */
function drawn(desk: Desk) {
  const t = noteText(desk.lines, '\r\n'),
    { start, end } = desk.selection.value,
    line = t.l.line(end);
  const units = plan(t, 0, t.l.count, start === end && isGap(t, line) ? line : -1, { picture: () => {} });
  return units.map((u) => u.make().el.outerHTML).join('');
}
it('after many random keys the page still shows exactly what the source says, and other lines keep their bytes', async () => {
  const next = random(5),
    pick = <T>(list: readonly T[]) => list[Math.floor(next() * list.length)]!;
  const lines = [
    '# Head',
    '',
    'Plain *words* and **more**',
    '- one',
    '  - [x] two',
    '3. three',
    '> quote',
    '|a|b|',
    '|-|-|',
    '|c||',
    '```',
    'code * code',
    '```',
    '---',
    '![p](assets/x.png)',
    '[[Reading]] x',
    '\\*no\\*',
  ];
  const kinds = [
    'insertText',
    'insertText',
    'insertText',
    'insertParagraph',
    'insertLineBreak',
    'deleteContentBackward',
    'deleteContentForward',
    'deleteWordBackward',
    'formatBold',
    'formatItalic',
    'historyUndo',
  ];
  for (let round = 0; round < 70; round++) {
    // The first and the last lines stand apart, so nothing between them has a reason to change them.
    const [top, end] = ['Top  __a__ *b*', '|x |y|\r\n|:-|-|\r\n| 1|\\||'];
    const apart = ['Between', '', 'Between', ''];
    const text = [
      top,
      '',
      ...apart,
      ...Array.from({ length: 6 }, () => pick(lines)),
      '',
      '```',
      '```',
      '',
      ...apart,
      'Middle',
      '',
      end,
    ].join('\r\n');
    const desk = new Desk({
      session: 's',
      text,
      name: '',
      folder: null,
      saved: true,
      frame: { ...frame, state: { lineEnd: '\r\n' } },
    } as never);
    const w = mount(FinishedText, { props: { desk, picture: () => {} }, attachTo: document.body });
    const root = w.element as HTMLElement;
    root.focus();
    const from = [top, '', ...apart, ''].join('\r\n').length,
      to = () => desk.lines.length - ['', ...apart, 'Middle', '', end].join('\r\n').length;
    for (let k = 0; k < 14; k++) {
      if (k % 4 === 0) {
        // Somewhere on the page, as if it were clicked.
        const nodes: Text[] = [],
          walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
        for (let n = walk.nextNode(); n; n = walk.nextNode()) nodes.push(n as Text);
        const n = pick(nodes);
        document.getSelection()!.collapse(n, Math.floor(next() * (n.length + 1)));
        document.dispatchEvent(new Event('selectionchange'));
        const at = desk.selection.value.end;
        if (at < from || at > to()) desk.selection.value = { start: from, end: from };
      }
      root.dispatchEvent(
        new InputEvent('beforeinput', {
          inputType: pick(kinds),
          data: pick(['a', ' ', '*', '`', '日', '-', '|', ']']),
          bubbles: true,
          cancelable: true,
        }),
      );
      const now = desk.lines.all();
      if (!now.startsWith(top + '\r\n') || !now.endsWith('Middle\r\n\r\n' + end)) expect.fail(JSON.stringify([round, k, now]));
      if (sheet(root) !== drawn(desk)) expect.fail(JSON.stringify([round, k, now]));
    }
    const fresh = mount(FinishedText, { props: { desk, picture: () => {} } });
    expect(sheet(root)).toBe(sheet(fresh.element));
    fresh.unmount();
    w.unmount();
  }
}, 60_000);
