import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { jobs } from '@/lib/store';
import FilesView from '@/views/FilesView.vue';

const bridge = vi.hoisted(() => ({ call: vi.fn(), draw: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), ...bridge }));

const file = (name: string): OpenedFile => ({ handle: name, name, revision: '1', bytes: 42, info: null, error: null });
const picture = { width: 1, height: 1, data: new Uint8ClampedArray(4), warnings: [] };
const paint = vi.fn();

beforeEach(() => {
  bridge.call.mockReset().mockResolvedValue(null);
  bridge.draw.mockReset().mockResolvedValue(picture);
  paint.mockReset();
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({
    putImageData: paint,
  } as unknown as CanvasRenderingContext2D);
  vi.stubGlobal('ImageData', class {});
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const files = (incoming: OpenedFile[]) => mount(FilesView, { props: { incoming }, attachTo: document.body });
async function move(page: ReturnType<typeof files>, key: string) {
  await page.get('[role="dialog"]').trigger('keydown', { key });
  await flushPromises();
}

it('opens only the selected file on Space, steps through a hundred files and releases the canvas on Escape', async () => {
  const page = files(Array.from({ length: 100 }, (_, i) => file(i % 2 ? i + '.pdf' : i + '.png')));
  const first = page.get('[aria-label="Quick look 0.png"]');
  expect(bridge.draw).not.toHaveBeenCalled();
  (first.element as HTMLButtonElement).focus();
  await first.trigger('keydown', { key: ' ' });
  await flushPromises();
  const canvas = page.get('canvas').element;
  for (let i = 0; i < 100; ++i) {
    if (i) await move(page, 'ArrowRight');
    expect(bridge.draw).toHaveBeenCalledTimes(i + 1);
    expect(bridge.draw).toHaveBeenLastCalledWith('thumb', { handle: i % 2 ? i + '.pdf' : i + '.png', max: 1024 });
    expect(page.findAll('canvas')).toHaveLength(1);
  }
  expect(paint).toHaveBeenCalledTimes(100);
  await move(page, 'ArrowLeft');
  await move(page, 'Escape');
  expect(canvas.width).toBe(0);
  expect(page.find('[role="dialog"]').exists()).toBe(false);
  expect(document.activeElement?.getAttribute('aria-label')).toBe('Quick look 98.png');
  expect(bridge.call).not.toHaveBeenCalled();
  page.unmount();
});

it('discards late text and shows only a small table, with no automatic media reads', async () => {
  const page = files(['note.txt', 'data.xlsx', 'song.mp3', 'film.mp4'].map(file));
  let finish!: (value: unknown) => void;
  bridge.call.mockReturnValueOnce(new Promise((resolve) => (finish = resolve))).mockResolvedValueOnce({
    headers: ['Number'],
    rows: Array.from({ length: 80 }, () => ({ cells: ['000125'] })),
    warnings: [],
  });
  await page.get('[aria-label="Quick look note.txt"]').trigger('click');
  await move(page, 'ArrowDown');
  finish({ text: 'Late text' });
  await flushPromises();
  expect(page.text()).not.toContain('Late text');
  expect(page.get('td').text()).toBe('000125');
  expect(page.findAll('tbody tr')).toHaveLength(25);
  await move(page, 'ArrowDown');
  await move(page, 'ArrowDown');
  expect(bridge.call).toHaveBeenCalledTimes(2);
  expect(bridge.draw).not.toHaveBeenCalled();
  expect(page.find('audio,video').exists()).toBe(false);
  page.unmount();
});

it('explains locked and broken files and can still show text after either', async () => {
  const page = files(['locked.pdf', 'broken.pdf', 'note.txt'].map(file));
  bridge.draw.mockRejectedValueOnce({ code: 'passwordRequired' }).mockRejectedValueOnce({ code: 'damaged', detail: 'broken' });
  bridge.call.mockResolvedValueOnce({ text: '<em>Plain text</em>' });
  await page.get('[aria-label="Quick look locked.pdf"]').trigger('click');
  await flushPromises();
  expect(page.get('[role="alert"]').text()).toContain('protected');
  await move(page, 'ArrowDown');
  expect(page.get('[role="alert"]').text()).toContain('damaged');
  await move(page, 'ArrowDown');
  expect(page.get('pre').text()).toBe('<em>Plain text</em>');
  page.unmount();
});

it('renders the first Word page from a private draft and releases the handle and job', async () => {
  const page = files([file('page.docx')]);
  const output = { handle: 'result', facts: { warnings: [] } };
  bridge.call.mockImplementation(async (name: string) => {
    if (name === 'start') return 'job';
    if (name === 'snapshot') return { job: 'job', state: 'completed', items: [{ outputs: [output] }] };
    if (name === 'useOutput') return file('private.pdf');
  });
  await page.get('[aria-label="Quick look page.docx"]').trigger('click');
  await flushPromises();
  const request = bridge.call.mock.calls[0]?.[1].request;
  expect(request.steps).toEqual([{ op: 'office-to-pdf' }]);
  expect(request.destination).toBeUndefined();
  expect(bridge.draw).toHaveBeenCalledWith('thumb', { handle: 'private.pdf', max: 1024 });
  expect(bridge.call).toHaveBeenCalledWith('forget', { handles: ['private.pdf'] });
  expect(bridge.call).toHaveBeenCalledWith('forgetJob', { job: 'job' });
  expect(jobs.has('job')).toBe(false);
  page.unmount();
});
