import { afterEach, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { OutputFile } from '@/bindings/OutputFile';
import type { Operation } from '@/bindings/Operation';
import ClipPreview from '@/components/ClipPreview.vue';

const players: Element[] = [];
const calls = vi.hoisted(() => ({ made: 0, samples: 0, stillShown: [] as string[], forgotten: [] as string[] }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (what: string, args: { handles?: string[] }) => {
    if (what === 'useOutput') return Promise.resolve({ handle: `shown-${++calls.made}` });
    if (what === 'start') return Promise.resolve(`job-${++calls.samples}`);
    if (what === 'lookAtMedia') return Promise.resolve([]);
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
const open = (more: object) =>
  mount(ClipPreview, {
    attachTo: document.body,
    props: { modelValue: {}, file, video: true, locked: false, batch: false, range: true, cuts: true, request: null, ...more },
  });

function playing(handle: string) {
  const player = document.querySelector(`[src$="/${handle}"]`);
  expect(player).not.toBeNull();
  players.push(player!);
}

afterEach(() => {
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
