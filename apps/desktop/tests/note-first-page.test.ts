import { beforeEach, expect, it, vi } from 'vitest';

const { call, tile } = vi.hoisted(() => ({ call: vi.fn(), tile: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<object>()), call }));
vi.mock('@/lib/tiles', async (real) => ({ ...(await real<object>()), tile }));
const { firstPage, kept } = await import('@/notes/links/firstPage');
const { decodeLink } = await import('@/notes/links/place');
beforeEach(() => {
  call.mockReset();
  tile.mockReset();
});

it('keeps the first page of a PDF as a picture of the notebook and closes the file', async () => {
  tile.mockResolvedValue({ toDataURL: () => 'data:image/jpeg;base64,AA' });
  call.mockImplementation(async (name: string) =>
    name === 'open'
      ? { session: 's', version: 1, info: { type: 'pdf', pages: [{ width: 600, height: 800 }, {}, {}] } }
      : name === 'notebook'
        ? 'assets/first.jpg'
        : null,
  );
  expect(await firstPage('h')).toEqual({ pages: 3, preview: 'assets/first.jpg' });
  expect(tile.mock.calls[0]![0]).toMatchObject({ page: 0, w: 480, h: 640 });
  expect(call).toHaveBeenCalledWith('close', { session: 's' });
});
it('gives a card without a picture when the file cannot be read', async () => {
  call.mockRejectedValue(new Error('password'));
  expect(await firstPage('h')).toEqual({});
});
it('takes only a picture of the notebook and a sensible number of pages for a card', () => {
  const link = (more: object) =>
    decodeLink(JSON.stringify({ version: 1, key: crypto.randomUUID(), id: 'a'.repeat(32), name: 'a.pdf', ...more }));
  expect(link({ pages: 3, preview: 'assets/first.jpg' })).toMatchObject({ pages: 3, preview: 'assets/first.jpg' });
  for (const more of [
    { pages: 0 },
    { pages: 1.5 },
    { preview: 'https://a.example/x.png' },
    { preview: 'assets/../x.png' },
    { preview: 5 },
  ])
    expect(link(more)).toBeUndefined();
});
it('reads the picture of a card once', async () => {
  call.mockResolvedValue('data:image/jpeg;base64,AA');
  const place = { key: 'k', id: 'i', name: 'a.pdf', preview: 'assets/once.jpg' };
  expect(kept(place)).toBeUndefined();
  await vi.waitFor(() => expect(kept(place)).toBe('data:image/jpeg;base64,AA'));
  expect(call).toHaveBeenCalledTimes(1);
});
