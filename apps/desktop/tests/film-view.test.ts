import { afterEach, beforeEach, expect, it, vi } from 'vitest';

if (!window.matchMedia) {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener() {},
    removeEventListener() {},
    addListener() {},
    removeListener() {},
    dispatchEvent() {
      return false;
    },
  })) as unknown as typeof window.matchMedia;
}
import { flushPromises, mount } from '@vue/test-utils';
import { computed } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import FilmView from '@/views/FilmView.vue';
import { tabVisible } from '@/lib/shortcuts';

const calls = vi.hoisted(() => ({ picked: [] as OpenedFile[] }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (what: string) => {
    if (what === 'pickFiles') return Promise.resolve(calls.picked);
    if (what === 'lookAtMedia') return Promise.resolve([]);
    return Promise.resolve(null);
  },
  asError: (e: unknown) => (e && typeof e === 'object' ? (e as { code?: string }) : { code: 'unknown' }),
  convertFileSrc: (h: string) => `/ffmedia/${h}`,
  native: false,
}));
vi.mock('@/lib/store', async (real) => ({
  ...(await real<typeof import('@/lib/store')>()),
  notify: vi.fn(),
  report: vi.fn(),
  openTool: vi.fn(),
  identify: (f: OpenedFile) => Promise.resolve(f),
}));
vi.mock('@/lib/clip', async (real) => ({
  ...(await real<typeof import('@/lib/clip')>()),
  mediaUrl: (h: string) => `/ffmedia/${h}`,
  brief: vi.fn(),
}));

function saved(clips: object[]) {
  localStorage.setItem(
    'quirehut.film.draft',
    JSON.stringify({ version: 1, id: 'p1', name: 'Video project', clips, selected: (clips[0] as { id: string }).id }),
  );
}

beforeEach(() => {
  localStorage.clear();
  calls.picked = [];
  if (!window.matchMedia) {
    window.matchMedia = ((q: string) => ({
      matches: false,
      media: q,
      addEventListener() {},
      removeEventListener() {},
      addListener() {},
      removeListener() {},
      dispatchEvent() {
        return false;
      },
    })) as unknown as typeof window.matchMedia;
  }
});

afterEach(() => {
  document.body.innerHTML = '';
  vi.restoreAllMocks();
});

it('offers Prepare a preview when the video cannot play, and shows a missing file', async () => {
  saved([
    {
      id: 'a',
      handle: 'h1',
      name: 'one.mp4',
      start: 0,
      end: null,
      duration: 10,
      volume: 1,
      title: '',
      transition: 'none',
      tint: 'none',
    },
    {
      id: 'b',
      handle: 'h2',
      name: 'gone.mp4',
      start: 0,
      end: null,
      duration: 8,
      volume: 1,
      title: '',
      transition: 'none',
      tint: 'none',
      missing: true,
    },
  ]);
  const view = mount(FilmView, {
    attachTo: document.body,
    global: { provide: { [tabVisible]: computed(() => true) } },
    props: { id: 't1', files: [] },
  });
  await flushPromises();

  // Missing file is shown clearly.
  const items = view.findAll('.clip-block');
  expect(items.some((i) => i.text().includes('gone.mp4'))).toBe(true);
  await items
    .find((i) => i.text().includes('gone.mp4'))!
    .find('.clip-body')
    .trigger('click');
  await flushPromises();
  expect(view.text()).toContain('is missing');

  // A video the player can't show offers Prepare a preview.
  await items
    .find((i) => i.text().includes('one.mp4'))!
    .find('.clip-body')
    .trigger('click');
  await flushPromises();
  const video = view.find('video');
  expect(video.exists()).toBe(true);
  await video.trigger('error');
  await flushPromises();
  const btn = view.findAll('button').find((b) => b.text() === 'Prepare a preview');
  expect(btn).toBeTruthy();
});
