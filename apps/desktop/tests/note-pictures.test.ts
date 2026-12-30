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

  /** What has the focus, as a screen reader names it. */
  const focused = () => document.activeElement?.getAttribute('aria-label') ?? document.activeElement?.textContent;
  const type = async (key: string, more: KeyboardEventInit = {}) => {
    const e = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...more });
    document.activeElement!.dispatchEvent(e);
    await flushPromises();
    await new Promise((r) => requestAnimationFrame(r));
    await flushPromises();
    return e.defaultPrevented;
  };
  const toTools = () => type('F10', { shiftKey: true });
  it('are reached with Shift+F10 or the menu key, and give the focus back to the words', async () => {
    expect(focused()).toBe('Note text');
    expect(app.get('.leave [role=status]').text()).toBe('Press Shift+F10 for the tools of this picture.');
    for (const open of [toTools, () => type('ContextMenu')]) {
      expect(await open()).toBe(true);
      expect(focused()).toBe('Picture width');
      expect(bar().getAttribute('aria-label')).toBe('Picture');
      for (const b of bar().querySelectorAll('button')) expect(b.getAttribute('aria-label')).toBeTruthy();
      // The note lost the focus a while ago, and the tools are still there.
      expect(await type('Escape')).toBe(true);
      expect(focused()).toBe('Note text');
      expect(bar()).toBeNull();
    }
    await toTools();
    await type('Tab', { shiftKey: true });
    expect(focused()).toBe('Note text');
    await toTools();
    [...bar().querySelectorAll('button')].at(-1)!.focus();
    await type('Tab');
    expect(focused()).toBe('Note text');
  });
  it('keep the focus while a key changes the size, step by step', async () => {
    await toTools();
    for (const width of ['95', '90']) {
      const range = document.activeElement as HTMLInputElement;
      await type('ArrowLeft');
      range.value = width;
      range.dispatchEvent(new Event('input', { bubbles: true }));
      range.dispatchEvent(new Event('change', { bubbles: true }));
      await flushPromises();
      expect(focused()).toBe('Picture width');
    }
    expect(await words()).toContain('![Boat](assets/boat.png){width=90%}');
  });
  it('go on where they were after the full size, and lead to the text that was found', async () => {
    const use = async (name: string) => {
      const b = [...bar().querySelectorAll('button')].find((x) => x.getAttribute('aria-label') === name)!;
      b.focus();
      b.click();
      await flushPromises();
    };
    await toTools();
    await use('Show it in full size');
    expect(focused()).toBe('Close');
    (document.activeElement as HTMLElement).click();
    await flushPromises();
    expect(focused()).toBe('Show it in full size');
    await use('Read the text in this picture');
    expect(focused()).toBe('Copy the text');
    await type('Escape');
    await toTools();
    await use('Remove the picture');
    expect(focused()).toBe('Note text');
    expect(app.get('.leave [role=status]').text()).toBe('');
    expect(await toTools()).toBe(false);
    expect(await words()).not.toContain('boat');
  });
  it('are in the Format menu, only while the cursor is at a picture', async () => {
    const entry = async () => {
      await app.get('[data-title=Format]').trigger('click');
      return app.get<HTMLButtonElement>('.functions [aria-label="Picture tools"]');
    };
    await (await entry()).trigger('click');
    await flushPromises();
    expect(focused()).toBe('Picture width');
    await type('Escape');
    await type('Home', { ctrlKey: true });
    expect((await entry()).element.disabled).toBe(true);
  });
});

describe('the tools of a link', () => {
  it('are reached with the key for links, and give the focus back', async () => {
    const own = { ...note, id: 'a', title: 'Trip', text: '[Ferry](https://example.com) at noon', links: [] };
    const frame = { state: { lineEnd: '\n' }, parts: [], headings: [], diagnostics: [], meta: [] };
    send.mockImplementation(async (name: string, { ask }: { ask: MarkdownAsk }) => {
      if (name === 'markdown')
        return ask.act === 'new' ? { session: 's', text: ask.text, frame } : { answer: { type: 'frame', data: frame } };
      const act = ask?.act as string;
      return act === 'list' ? { notes: [own], deleted: [] } : act === 'read' ? own : null;
    });
    const app = mount(NotesView, { props: { id: 'notes' }, attachTo: document.body });
    await flushPromises();
    const field = app.get<HTMLElement>('.finished').element;
    const key = async (key: string, more: KeyboardEventInit = {}) => {
      document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...more }));
      await flushPromises();
      await new Promise((r) => requestAnimationFrame(r));
      await flushPromises();
    };
    field.focus();
    await key('Home', { ctrlKey: true });
    expect(app.get('.leave [role=status]').text()).toBe('Press Ctrl+K for the tools of this link.');
    await key('k', { ctrlKey: true });
    expect(document.activeElement!.getAttribute('aria-label')).toBe('Change the link');
    await key('Escape');
    expect(document.activeElement).toBe(field);
    await key('k', { ctrlKey: true });
    document.querySelector<HTMLElement>('.selection-tools [aria-label="Remove the link"]')!.click();
    await flushPromises();
    expect(document.activeElement).toBe(field);
    expect(app.find('.finished .to').exists()).toBe(false);
    app.unmount();
    await flushPromises();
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
