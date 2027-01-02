import { afterEach, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { computed, ref } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { OutputFile } from '@/bindings/OutputFile';
import type { Operation } from '@/bindings/Operation';
import ClipPreview from '@/components/ClipPreview.vue';
import { tabVisible } from '@/lib/shortcuts';

const players: Element[] = [];
const calls = vi.hoisted(() => ({ made: 0, samples: 0, stillShown: [] as string[], forgotten: [] as string[] }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (what: string, args: { handles?: string[]; handle?: string; ask?: { look: string } }) => {
    if (what === 'useOutput') return Promise.resolve({ handle: `shown-${++calls.made}` });
    if (what === 'start') return Promise.resolve(`job-${++calls.samples}`);
    if (what === 'lookAtMedia' && args.ask?.look === 'levels') {
      return Promise.resolve(args.handle === 'shown-1' ? { blocks: [1], rms: 0.5 } : { blocks: [0.5], rms: 0.25 });
    }
    if (what === 'lookAtMedia') return Promise.resolve(['']);
    for (const h of what === 'forget' ? args.handles! : []) {
      calls.forgotten.push(h);
      // A player goes on loading what it was given, even after it has left the page.
      if (players.some((p) => p.getAttribute('src')?.endsWith(h))) calls.stillShown.push(h);
    }
    return Promise.resolve(null);
  },
}));
vi.mock('@/lib/store', async (real) => ({
  ...(await real<typeof import('@/lib/store')>()),
  finished: () => Promise.resolve({ items: [{ outputs: [{ handle: 'sample', facts: { bytes: 10 } }] }] }),
}));

const file = {
  handle: 'original',
  revision: '1',
  name: 'trip.mp4',
  bytes: 100,
  info: { type: 'media', details: { duration: 12, videoTracks: 1, audioTracks: 0, readable: true, codec: 'h264' } },
  error: null,
} as unknown as OpenedFile;
const output = { handle: 'result', name: 'trip.webm', saved: false, facts: { bytes: 50 } } as unknown as OutputFile;
const step = (bitrateKbps: number) => ({ op: 'media', format: 'webm', settings: { bitrateKbps } }) as unknown as Operation;
const visible = ref(true);
const open = (more: object) =>
  mount(ClipPreview, {
    attachTo: document.body,
    global: { provide: { [tabVisible]: computed(() => visible.value) } },
    props: { modelValue: {}, file, video: true, locked: false, batch: false, range: true, cuts: true, request: null, ...more },
  });

function playing(handle: string) {
  const player = document.querySelector(`[src$="/${handle}"]`);
  expect(player).not.toBeNull();
  players.push(player!);
}

afterEach(() => {
  vi.restoreAllMocks();
  players.length = 0;
  document.body.innerHTML = '';
  Object.assign(calls, { made: 0, samples: 0, stillShown: [], forgotten: [] });
});

it('lets go of a result in the player before the engine forgets it', async () => {
  const view = open({ output });
  await flushPromises();
  playing('shown-1');
  await view.setProps({ output: { ...output, saved: true } });
  await flushPromises();
  playing('shown-2');
  view.unmount();
  await flushPromises();
  expect(calls.forgotten).toEqual(['shown-1', 'shown-2']);
  expect(calls.stillShown).toEqual([]);
});

it('lets go of a sample in the player before the engine forgets it', async () => {
  const view = open({ request: { step: step(500), extras: [] } });
  await flushPromises();
  await view
    .findAll('button')
    .find((b) => b.text() === 'Try 5 seconds')!
    .trigger('click');
  await flushPromises();
  playing('shown-1');
  await view.setProps({ request: { step: step(900), extras: [] } });
  await flushPromises();
  expect(calls.forgotten).toEqual(['shown-1']);
  expect(calls.stillShown).toEqual([]);
  view.unmount();
});

it('lets go of the first sample before the engine forgets it for a second one', async () => {
  const view = open({ request: { step: step(500), extras: [] } });
  await flushPromises();
  const again = () =>
    view
      .findAll('button')
      .find((b) => b.text() === 'Try 5 seconds')!
      .trigger('click');
  await again();
  await flushPromises();
  playing('shown-1');
  await again();
  await flushPromises();
  expect(calls.forgotten).toEqual(['shown-1']);
  expect(calls.stillShown).toEqual([]);
  view.unmount();
});

it('lets go of a light copy before the engine forgets it for another stretch', async () => {
  const view = open({});
  await flushPromises();
  await view.find('video').trigger('error');
  await view
    .findAll('button')
    .find((b) => b.text() === 'Prepare a preview')!
    .trigger('click');
  await flushPromises();
  playing('shown-1');
  const player = view.find('video').element;
  Object.defineProperty(player, 'readyState', { value: 4 });
  Object.defineProperty(player, 'duration', { value: 2 });
  await view.findAll('[aria-label^="Seek to"]').at(-1)!.trigger('click');
  await flushPromises();
  expect(calls.forgotten).toEqual(['shown-1']);
  expect(calls.stillShown).toEqual([]);
  view.unmount();
});

it('offers to play the selection again after its tab was left while playing', async () => {
  vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue();
  // Loading nothing empties a player without a pause.
  vi.spyOn(HTMLMediaElement.prototype, 'load').mockImplementation(function (this: HTMLMediaElement) {
    this.dispatchEvent(new Event('emptied'));
  });
  const view = open({});
  await flushPromises();
  const button = () => view.findAll('button').find((b) => /^(Play selection|Pause)$/.test(b.text()))!;
  await button().trigger('click');
  expect(button().text()).toBe('Pause');
  visible.value = false;
  await flushPromises();
  visible.value = true;
  await flushPromises();
  expect(button().text()).toBe('Play selection');
  view.unmount();
});

it('steps in milliseconds from the keyboard and leaves timing intact when silencing a range', async () => {
  const view = open({
    file: { ...file, info: { type: 'media', details: { duration: 12, audioTracks: 1, videoTracks: 0 } } },
    video: false,
    modelValue: { start: 0.125, duration: 1.126, silences: '' },
  });
  const player = view.get('audio').element;
  Object.defineProperty(player, 'readyState', { value: 4 });
  Object.defineProperty(player, 'duration', { value: 12 });
  await view.get('[aria-label="Playhead"]').trigger('keydown', { key: 'ArrowRight', shiftKey: true });
  expect(player.currentTime).toBe(0.001);
  await view.get('[data-media-field="silences"]').trigger('click');
  expect(view.emitted('update:modelValue')?.at(-1)?.[0]).toMatchObject({ start: null, duration: null, silences: '0.125-1.251' });
  view.unmount();
});

it('skips overlapping cuts and loops to the first kept time', async () => {
  vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue();
  const view = open({ modelValue: { start: 0.5, duration: 7.5, cuts: '0-1, 0.9-2, 5-6' } });
  const player = view.get('video').element;
  Object.defineProperty(player, 'readyState', { value: 4 });
  Object.defineProperty(player, 'duration', { value: 12 });
  await view.get('.loop').trigger('click');
  await view
    .findAll('button')
    .find((b) => b.text() === 'Play selection')!
    .trigger('click');
  expect(player.currentTime).toBe(2);
  player.currentTime = 5.1;
  await view.get('video').trigger('timeupdate');
  expect(player.currentTime).toBe(6);
  player.currentTime = 8;
  await view.get('video').trigger('timeupdate');
  expect(player.currentTime).toBe(2);
  view.unmount();
});

it('matches only playback levels for the same excerpt, and releases both players after an edit', async () => {
  vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue();
  const request = (gainDb: number) => ({ step: { op: 'media', format: 'wav', settings: { gainDb } } as Operation, extras: [] });
  const view = open({
    file: { ...file, name: 'sound.wav', info: { type: 'media', details: { duration: 12, audioTracks: 1, videoTracks: 0 } } },
    video: false,
    modelValue: { gainDb: 6 },
    request: request(6),
  });
  const button = (label: string) => view.findAll('button').find((b) => b.text().startsWith(label))!;
  await button('Try 5 seconds').trigger('click');
  await flushPromises();
  playing('shown-1');
  expect(view.text()).toContain('reaches full scale');
  expect(calls.samples).toBe(1);
  await button('Compare from').trigger('click');
  await flushPromises();
  playing('shown-2');
  const unprocessed = view.get<HTMLAudioElement>('[aria-label="Original excerpt"]');
  const processed = view.get<HTMLAudioElement>('[aria-label="Sample of the result"]');
  await unprocessed.trigger('loadedmetadata');
  expect(unprocessed.element.volume).toBe(1);
  expect(processed.element.volume).toBe(0.5);
  expect(view.text()).toContain('RMS matched');
  processed.element.currentTime = 1.5;
  await button('Original').trigger('click');
  expect(unprocessed.element.currentTime).toBe(1.5);
  await view.setProps({ request: request(9) });
  await flushPromises();
  expect(calls.stillShown).toEqual([]);
  expect(calls.forgotten.sort()).toEqual(['shown-1', 'shown-2']);
  view.unmount();
});
