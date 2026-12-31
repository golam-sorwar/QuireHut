import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ref } from 'vue';
import type { MarkdownAsk } from '@/bindings/MarkdownAsk';
import type { NoteFile } from '@/bindings/NoteFile';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { parse } from '@/lib/markdown/inline';
import { Lines } from '@/lib/markdown/text';
import { dropped } from '@/lib/store';
import { beside, described, pictureAt, resized, widthOf } from '@/notes/write/pictures';
import { useSeenPictures } from '@/notes/write/seen';
import { noteText } from '@/notes/write/shapes';
import NotesView from '@/views/NotesView.vue';
import { note } from './workspace-examples';

const send = vi.hoisted(() => vi.fn());
const draw = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (original) => ({ ...(await original<typeof import('@/lib/bridge')>()), call: send, draw }));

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
    const pair = '![a](a.png)\r\n\r\n![b](b.png) ![c](c.png)';
    const together = join(pair)!;
    expect(after(pair, together).slice(together.selection.start)).toBe('![c](c.png){width=32%}');
    for (const text of ['![a](a.png)', 'Words\n\n![b](b.png)', '![a](a.png)\n\nSee ![b](b.png)', '- ![a](a.png)\n\n![b](b.png)'])
      expect(join(text)).toBeNull();
  });
});

describe('the tools of a picture', () => {
  const frame = { state: { lineEnd: '\n' }, parts: [], headings: [], diagnostics: [], meta: [] };
  let app: VueWrapper, saves: NoteFile[];
  beforeEach(async () => {
    localStorage.clear();
    send.mockClear();
    saves = [];
    const own = {
      ...note,
      id: 'a',
      title: 'Trip',
      text: 'Look\n\n![Boat](assets/boat.png)\n\nEnd\n\n![Sea](assets/sea.png)![Pier](assets/pier.png)',
      links: [],
    };
    send.mockImplementation(async (name: string, { ask, handle }: { ask: MarkdownAsk & { note: NoteFile }; handle: string }) => {
      if (name === 'open')
        return { session: 'photo', bytes: 900, info: { type: 'image', frames: 1, width: 24, height: 32, orientation: 6 } };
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
      if (act === 'asset') return 'assets/copy.png';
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
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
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
  function conversion() {
    vi.stubGlobal('ImageData', class {});
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({
      putImageData: vi.fn(),
      drawImage: vi.fn(),
      getImageData: () => ({ data: new Uint8ClampedArray(4) }),
    } as never);
    vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation((done, type) => done(new Blob(['copy'], { type })));
  }
  const file = (name: string, handle = name) => ({ name, handle, bytes: 1 }) as OpenedFile;
  it('keeps the dropped animation notice beside the refusal and says that attaching links the original', async () => {
    conversion();
    const original = send.getMockImplementation()!;
    send.mockImplementation(async (name, args) => {
      if (name === 'open') return { session: 'moving', info: { type: 'image', frames: 2, width: 1, height: 1 } };
      if (name === 'linkFile') return 'a'.repeat(32);
      return original(name, args);
    });
    draw.mockResolvedValueOnce({ width: 1, height: 1, data: new Uint8ClampedArray(4), warnings: [] });
    dropped.value!([file('Moving.gif'), file('Broken.png', ''), file('Plan.csv')]);
    await flushPromises();
    const choice = document.querySelectorAll<HTMLButtonElement>('[role=dialog] .way')[1]!;
    expect(choice.textContent).toMatch(/link.*not a copy/i);
    choice.click();
    await vi.waitFor(() => expect(app.text()).toContain('Not added: Broken.png'));
    const notice = app.get('.notice-line.check').text();
    expect(notice).toContain('Moving.gif');
    expect(notice).toMatch(/first frame/i);
    expect(notice).toMatch(/animation/i);
    expect(notice).not.toContain('smaller');
    expect(await words()).toContain('![Moving](assets/copy.png)');
  });
  it('distinguishes a reduced picture from a file linked without a prompt', async () => {
    conversion();
    const original = send.getMockImplementation()!;
    send.mockImplementation(async (name, args) => {
      if (name === 'open') return { session: 'large', info: { type: 'image', frames: 1, width: 8192, height: 2 } };
      if (name === 'linkFile') return 'b'.repeat(32);
      return original(name, args);
    });
    draw.mockResolvedValueOnce({ width: 4096, height: 1, data: new Uint8ClampedArray(4096 * 4), warnings: [] });
    dropped.value!([{ ...file('Large.png'), bytes: 9 << 20 }, file('Sound.wav')]);
    await vi.waitFor(() => expect(app.text()).toContain('Added as a smaller copy: Large.png'));
    const notice = app.get('.notice-line.check').text();
    expect(notice).toContain('Linked, not copied: Sound.wav');
    expect(notice).not.toMatch(/animation|first frame/i);
  });
  it('continues past a refused paste and reports only the animation converted to a still picture', async () => {
    conversion();
    const bitmap = vi.fn().mockRejectedValueOnce(new Error()).mockResolvedValueOnce({ width: 1, height: 1, close: vi.fn() });
    vi.stubGlobal('createImageBitmap', bitmap);
    const files = [
      new File(['a'], 'Broken.gif', { type: 'image/gif' }),
      new File(['b'], 'Motion.gif', { type: 'image/gif' }),
      new File(['c'], 'AsIs.webp', { type: 'image/webp' }),
    ];
    await app.get('.finished').trigger('paste', { clipboardData: { files } });
    await vi.waitFor(() => expect(app.get('.notice-line.check').text()).toContain('Motion.gif'));
    const notice = app.get('.notice-line.check').text();
    expect(notice).toContain('Not added: Broken.gif');
    expect(notice).toMatch(/first frame/i);
    expect(notice).not.toContain('AsIs.webp');
    expect(bitmap).toHaveBeenCalledTimes(2);
    expect(send).toHaveBeenCalledWith('notebook', { ask: { act: 'asset', data: 'data:image/webp;base64,Yw==' } });
    // A save that began before the paste ends first, and it holds the note without the pictures.
    await vi.waitFor(async () => expect((await words())?.match(/!\[Picture\]\(assets\/copy.png\)/g)).toHaveLength(2));
  });
  it('keeps an ordinary dropped WebP byte for byte without a conversion notice', async () => {
    draw.mockClear();
    send.mockResolvedValueOnce('assets/kept.webp');
    dropped.value!([file('Still.webp')]);
    await flushPromises();
    expect(send).toHaveBeenCalledWith('notebook', { ask: { act: 'keepPicture', handle: 'Still.webp' } });
    expect(draw).not.toHaveBeenCalled();
    expect(app.find('.notice-line.check').exists()).toBe(false);
    expect(await words()).toContain('![Still](assets/kept.webp)');
  });
  it('crops the upright worker pixels by keyboard and stores only the approved preview under a new name', async () => {
    const paint = vi.fn();
    vi.stubGlobal('ImageData', class {});
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({ putImageData: vi.fn(), drawImage: paint } as never);
    vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation((done, type) => done(new Blob(['copy'], { type })));
    draw.mockResolvedValueOnce({ width: 24, height: 32, data: new Uint8ClampedArray(24 * 32 * 4), warnings: [] });
    await press('Crop and compress');
    const dialog = document.querySelector<HTMLElement>('[role=dialog]')!;
    expect(draw).toHaveBeenCalledWith('preview', { session: 'photo', steps: [], max: 4096, extras: [] });
    expect(send).toHaveBeenCalledWith('close', { session: 'photo' });
    expect(send).toHaveBeenCalledWith('forget', { handles: ['h'] });
    expect(dialog.querySelector('select')).toBeNull();
    dialog.querySelector<HTMLElement>('[aria-label="left handle"]')!.focus();
    await type('ArrowRight', { shiftKey: true });
    const click = (text: string) => [...dialog.querySelectorAll('button')].find((x) => x.textContent!.trim() === text)!.click();
    click('Preview copy');
    await vi.waitFor(() => expect(dialog.querySelector('img')?.src).toBe('data:image/png;base64,Y29weQ=='));
    expect(paint).toHaveBeenCalledWith(expect.any(HTMLCanvasElement), 10, 0, 14, 32, 0, 0, 14, 32);
    expect(send.mock.calls.some(([, args]) => args?.ask?.act === 'asset')).toBe(false);
    click('Use copy');
    await flushPromises();
    expect(send).toHaveBeenCalledWith('notebook', { ask: { act: 'asset', data: 'data:image/png;base64,Y29weQ==' } });
    expect(await words()).toBe('Look\n\n![Boat](assets/copy.png)\n\nEnd\n\n![Sea](assets/sea.png)![Pier](assets/pier.png)');
  });
  it('refuses an animation without taking the first frame or writing a copy', async () => {
    draw.mockClear();
    send
      .mockResolvedValueOnce({ handle: 'animated' })
      .mockResolvedValueOnce({ session: 'a', info: { type: 'image', frames: 2 } });
    await press('Crop and compress');
    expect(document.querySelector('[role=dialog] [role=alert]')?.textContent).toContain('Only still pictures');
    expect(draw).not.toHaveBeenCalled();
    expect(send).toHaveBeenCalledWith('close', { session: 'a' });
    expect(send).toHaveBeenCalledWith('forget', { handles: ['animated'] });
    await type('Escape');
    expect(document.querySelector('[role=dialog]')).toBeNull();
    expect(send.mock.calls.some(([, args]) => args?.ask?.act === 'asset')).toBe(false);
  });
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
  it('takes F6 to the tools of a keyboard-selected picture before leaving the note', async () => {
    expect(await type('ArrowRight', { shiftKey: true })).toBe(true);
    expect(await type('F6')).toBe(true);
    expect(focused()).toBe('Picture width');
    expect(await type('F6', { shiftKey: true })).toBe(true);
    expect(focused()).toBe('Note text');
    expect(await type('F6', { shiftKey: true })).toBe(true);
    expect(focused()).toBe('Picture width');
  });
  it('edits the next picture with no separating space and returns to it after Apply and Escape', async () => {
    await app.findAll('.pic')[1]!.trigger('mousedown');
    expect(await type('ArrowRight')).toBe(true);
    expect(await toTools()).toBe(true);
    await press('Caption');
    const caption = bar().querySelector('input')!;
    expect(document.activeElement).toBe(caption);
    caption.value = 'Second picture';
    caption.dispatchEvent(new Event('input'));
    await press('Apply');
    expect(focused()).toBe('Note text');
    expect(await words()).toContain('![Sea](assets/sea.png)![Pier](assets/pier.png "Second picture")');
    await toTools();
    await press('Caption');
    expect((document.activeElement as HTMLInputElement).value).toBe('Second picture');
    await type('Escape');
    expect(focused()).toBe('Note text');
  });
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
