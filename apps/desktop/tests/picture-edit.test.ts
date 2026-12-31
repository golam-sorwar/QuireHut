import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { pictureCopy } from '@/lib/pictureEdit';
import WordPicture from '@/words/WordPicture.vue';

const picture = Object.freeze({ data: 'aW1hZ2U=', width: 160, description: 'Plan' });
const open = async () => {
  const app = mount(WordPicture, { props: { picture, disabled: false }, attachTo: document.body });
  const image = app.get('img').element;
  Object.defineProperties(image, {
    naturalWidth: { value: 320 },
    naturalHeight: { value: 240 },
    decode: { value: async () => {} },
  });
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({ drawImage: vi.fn() } as never);
  expect(app.get('figure').attributes('tabindex')).toBe('0');
  const crop = app.findAll('details button').find((b) => b.text() === 'Crop and compress')!;
  await crop.trigger('click');
  await flushPromises();
  return app;
};
const dialog = () => document.querySelector<HTMLElement>('[role=dialog]')!;
const button = (text: string) => [...dialog().querySelectorAll('button')].find((x) => x.textContent!.trim() === text)!;
afterEach(() => vi.restoreAllMocks());

it('previews a reduced PNG and applies one new Word picture without changing its description or page width', async () => {
  const app = await open();
  try {
    const encode = vi
      .spyOn(HTMLCanvasElement.prototype, 'toBlob')
      .mockImplementation((done, type) => done(new Blob(['copy'], { type })));
    const size = dialog().querySelector<HTMLInputElement>('input[type=range]')!;
    size.value = '50';
    size.dispatchEvent(new Event('input'));
    await flushPromises();
    button('Preview copy').focus();
    button('Preview copy').click();
    await vi.waitFor(() => expect(dialog().querySelector('img')?.src).toBe('data:image/png;base64,Y29weQ=='));
    expect(document.activeElement).toBe(button('Use copy'));
    expect(dialog().textContent).toContain('160 × 120');
    expect(app.emitted('change')).toBeUndefined();
    size.value = '25';
    size.dispatchEvent(new Event('input'));
    await flushPromises();
    expect(button('Use copy').disabled).toBe(true);
    button('Preview copy').click();
    await vi.waitFor(() => expect(button('Use copy').disabled).toBe(false));
    expect(dialog().textContent).toContain('80 × 60');
    button('Use copy').click();
    await flushPromises();
    expect(encode).toHaveBeenCalledTimes(2);
    expect(app.emitted('change')).toEqual([[{ ...picture, data: 'Y29weQ==' }]]);
  } finally {
    app.unmount();
  }
});

it('refuses an oversized Word PNG and cancels without changing the document', async () => {
  const app = await open();
  try {
    vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation((done, type) =>
      done(new Blob([new Uint8Array((1 << 20) + 1)], { type })),
    );
    button('Preview copy').click();
    await flushPromises();
    expect(dialog().querySelector('[role=alert]')?.textContent).toContain('1 MiB');
    expect(button('Use copy').disabled).toBe(true);
    button('Cancel').click();
    await flushPromises();
    expect(dialog()).toBeNull();
    expect(app.emitted('change')).toBeUndefined();
  } finally {
    app.unmount();
  }
});

it('checks crop bounds and the separate notebook limit before offering the copy', async () => {
  const source = document.createElement('canvas');
  const input = { width: source.width, height: source.height, bytes: 100, opaque: true };
  const area = { x: 0, y: 0, w: source.width, h: source.height };
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({ drawImage: vi.fn() } as never);
  const encode = vi
    .spyOn(HTMLCanvasElement.prototype, 'toBlob')
    .mockImplementation((done, type) => done(new Blob([new Uint8Array((8 << 20) + 1)], { type })));
  for (const bad of [{ x: -1 }, { x: 1 }, { y: 1 }, { h: 0 }, { w: Number.NaN }])
    await expect(pictureCopy(source, input, { ...area, ...bad }, 100)).rejects.toThrow('inside');
  expect(encode).not.toHaveBeenCalled();
  await expect(pictureCopy(source, input, area, 100, 70)).rejects.toThrow('8 MiB');
  expect(encode).toHaveBeenCalledWith(expect.any(Function), 'image/jpeg', 0.7);
});
