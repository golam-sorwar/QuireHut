import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ref } from 'vue';
import type { MarkdownAsk } from '@/bindings/MarkdownAsk';
import type { NoteFile } from '@/bindings/NoteFile';
import { parse } from '@/lib/markdown/inline';
import { Lines } from '@/lib/markdown/text';
import { beside, described, pictureAt, resized, widthOf } from '@/notes/write/pictures';
import { useSeenPictures } from '@/notes/write/seen';
import { noteText } from '@/notes/write/shapes';
import NotesView from '@/views/NotesView.vue';
import { note } from './workspace-examples';

const send = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (original) => ({ ...(await original<typeof import('@/lib/bridge')>()), call: send }));

const after = (text: string, c: { edits: { range: { start: number; end: number }; text: string }[] } | null) => {
  const { range, text: words } = c!.edits[0]!;
  return text.slice(0, range.start) + words + text.slice(range.end);
};
describe('a picture as it is written', () => {
  it('is read with its width and its caption, and other braces stay words', () => {
    expect(parse('![A cat](assets/a.png "Our cat"){width=40%}')).toMatchObject([
      { kind: 'picture', text: 'A cat', to: 'assets/a.png', caption: 'Our cat', width: 40 },
    ]);
    for (const s of ['![x](a.png){.small}', '![x](a.png){width=0%}', '![x](a.png){width=300%}', '![x](a.png){width=40%'])
      expect(parse(s)).toHaveLength(2);
    for (const s of ['a ![x](a.png){width=40%} b', '![x](a.png){#one width="5%"}{width=6%}'])
      expect(
        parse(s)
          .map((l) => l.src)
          .join(''),
      ).toBe(s);
  });
  it('gets another size without losing what else stands there', () => {
    const text = 'Before ![A](a.png "T"){#fig:a width=50% align=left} after',
      x = pictureAt(new Lines(text), 7)!;
    expect(widthOf(x)).toBe(50);
    expect(after(text, resized(x, 25))).toBe('Before ![A](a.png "T"){#fig:a align=left width=25%} after');
    expect(after(text, resized(x, 100))).toBe('Before ![A](a.png "T"){#fig:a align=left} after');
    expect(after(text, described(x, 'A [cat]', 'Say "hi"'))).toBe(
      'Before ![A [cat]](a.png "Say \\"hi\\""){#fig:a width=50% align=left} after',
    );
  });
  it('goes beside the one above only when both lines hold nothing but pictures', () => {
    const join = (text: string) => {
      const l = new Lines(text);
      return beside(noteText(l, '\n'), text.lastIndexOf('!['));
    };
    const two = '# Trip\n\n![a](a.png)\n\n![b](b.png "B")\n\nEnd';
    expect(after(two, join(two))).toBe('# Trip\n\n![a](a.png){width=49%} ![b](b.png "B"){width=49%}\n\nEnd');
    const three = '![a](a.png){width=49%} ![b](b.png){width=49%}\n![c](c.png)';
    expect(after(three, join(three))).toBe('![a](a.png){width=32%} ![b](b.png){width=32%} ![c](c.png){width=32%}');
    for (const text of ['![a](a.png)', 'Words\n\n![b](b.png)', '![a](a.png)\n\nSee ![b](b.png)', '- ![a](a.png)\n\n![b](b.png)'])
      expect(join(text)).toBeNull();
  });
});

describe('the tools of a picture', () => {
  const frame = { state: { lineEnd: '\n' }, parts: [], headings: [], diagnostics: [], meta: [] };
  let app: VueWrapper, saves: NoteFile[];
  beforeEach(async () => {
    localStorage.clear();
    saves = [];
    const own = { ...note, id: 'a', title: 'Trip', text: 'Look\n\n![Boat](assets/boat.png)\n\nEnd', links: [] };
    send.mockImplementation(async (name: string, { ask, handle }: { ask: MarkdownAsk & { note: NoteFile }; handle: string }) => {
      if (name === 'markdown')
        return ask.act === 'new' ? { session: 's', text: ask.text, frame } : { answer: { type: 'frame', data: frame } };
      if (name === 'recognise')
        return {
          words:
            handle === 'h'
              ? [
                  { text: '1.', block: 0, line: 0, space: true },
                  { text: '*Ahoy*', block: 0, line: 0 },
                ]
              : [],
        };
      const act = ask?.act as string;
      if (act === 'list') return { notes: [own], deleted: [] };
      if (act === 'read') return own;
      if (act === 'image') return 'data:image/png;base64,AA';
      if (act === 'openPicture') return { handle: 'h', name: 'boat.png' };
      if (act === 'save') {
        saves.push(ask.note);
        return { ...ask.note, revision: 'v' + saves.length };
      }
      return null;
    });
    app = mount(NotesView, { props: { id: 'notes' }, attachTo: document.body });
    await flushPromises();
    app.element
      .querySelector('.pic img')!
      .dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true, detail: 1 }));
    await flushPromises();
    await new Promise((r) => requestAnimationFrame(r));
    await flushPromises();
  });
  afterEach(async () => {
    app.unmount();
    await flushPromises();
  });
  const bar = (): HTMLElement => document.querySelector('.picture-tools')!;
  const press = async (name: string) => {
    const b = [...bar().querySelectorAll('button')].find(
      (x) => (x.getAttribute('aria-label') ?? x.textContent!.trim()) === name,
    )!;
    b.click();
    await flushPromises();
  };
  const words = async () => {
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 's', ctrlKey: true, bubbles: true }));
    await flushPromises();
    return saves.at(-1)?.text;
  };
  it('show when it is clicked, and change its size', async () => {
    const range = bar().querySelector('input')!;
    expect(range.value).toBe('100');
    range.value = '45';
    range.dispatchEvent(new Event('input'));
    expect(app.get<HTMLElement>('.pic').element.style.width).toBe('45%');
    range.dispatchEvent(new Event('change'));
    await flushPromises();
    expect(await words()).toContain('![Boat](assets/boat.png){width=45%}');
  });
  it('give it a caption', async () => {
    await press('Caption');
    const [caption] = bar().querySelectorAll<HTMLInputElement>('input');
    caption!.value = 'Our boat';
    caption!.dispatchEvent(new Event('input'));
    bar()
      .querySelector('form')!
      .dispatchEvent(new Event('submit', { cancelable: true }));
    await flushPromises();
    expect(app.element.querySelector('.pic small')!.textContent).toBe('Our boat');
    expect(await words()).toContain('![Boat](assets/boat.png "Our boat")');
  });
  it('put the text in it below, as words only, and let the file go', async () => {
    await press('Read the text in this picture');
    expect(send).toHaveBeenCalledWith('forget', { handles: ['h'] });
    await press('Put the text below');
    expect(await words()).toContain('![Boat](assets/boat.png)\n\n1\\. \\*Ahoy\\*\n\nEnd');
  });
  it('show it in full size and take it away', async () => {
    await press('Show it in full size');
    expect(document.querySelector('.picture-full img')).not.toBeNull();
    document.querySelector<HTMLElement>('[role=dialog] .picture-done button')!.click();
    await flushPromises();
    await new Promise((r) => requestAnimationFrame(r));
    await flushPromises();
    expect(document.querySelector('.picture-full')).toBeNull();
    await press('Remove the picture');
    expect(await words()).not.toContain('boat');
  });
});

describe('the words in pictures', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());
  const asset = (n: number) => `assets/${String(n).repeat(32)}.png`;
  it('are read once, one after the other, when nobody writes', async () => {
    const asked: string[] = [];
    send.mockImplementation(async (name: string, args: { ask?: { act: string; reference: string; words?: string } }) => {
      if (name === 'recognise') return { words: [{ text: 'Ferry', block: 0, line: 0 }] };
      if (name !== 'notebook') return null;
      const { act, reference, words } = args.ask!;
      asked.push([act, reference[7], words].filter((x) => x !== undefined).join(' '));
      if (act === 'openPicture') return { handle: 'h' };
      // The second one was read on another day.
      return act === 'pictureWords' && reference === asset(2);
    });
    const text = ref(`![a](${asset(1)}) ![b](${asset(2)}) ![web](https://example.com/c.png)`);
    const w = mount({
      setup: () => (
        useSeenPictures(
          () => text.value,
          () => text.value,
        ),
        () => null
      ),
    });
    await vi.advanceTimersByTimeAsync(3000);
    text.value += ' more';
    await vi.advanceTimersByTimeAsync(3000);
    expect(asked).toEqual([]);
    await vi.advanceTimersByTimeAsync(2000);
    expect(asked).toEqual(['pictureWords 1', 'openPicture 1', 'pictureWords 1 Ferry', 'pictureWords 2']);
    text.value += ' again';
    await vi.advanceTimersByTimeAsync(9000);
    expect(asked).toHaveLength(4);
    w.unmount();
  });
});
