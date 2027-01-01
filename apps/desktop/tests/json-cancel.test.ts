import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { defineComponent } from 'vue';
import { session } from '@/lib/studio/session';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
afterEach(() => {
  call.mockReset();
});

it('stops the process of a conversion on Cancel and on leaving, but not once it has ended', async () => {
  vi.stubGlobal('Worker', undefined);
  let studio!: ReturnType<typeof session>;
  const w = mount(
    defineComponent(() => {
      studio = session(false);
      return () => null;
    }),
  );
  studio.live.value = false;
  studio.mode.value = 'Convert';
  studio.source.value = '{"a":1}';
  await flushPromises();
  const asked = (kind: string) => call.mock.calls.filter(([, ask]) => ask.kind === kind).map(([, ask]) => ask.params.task);
  let late!: (value: unknown) => void;
  call.mockImplementation((_: string, { kind }: { kind: string }) =>
    kind === 'devtools.convert' ? new Promise((resolve) => (late = resolve)) : Promise.resolve(true),
  );
  studio.run(true);
  await flushPromises();
  expect(studio.busy.value).toBe(true);
  studio.cancel();
  expect(studio.busy.value).toBe(false);
  expect(asked('devtools.cancel')).toEqual(asked('devtools.convert'));
  late({ output: 'late: 1', warnings: [] });
  await flushPromises();
  expect(studio.result.value.output).toBe('');

  studio.run(true);
  await flushPromises();
  late({ output: 'a: 1\n', warnings: [] });
  await flushPromises();
  expect(studio.result.value.output).toBe('a: 1\n');
  expect(asked('devtools.cancel')).toHaveLength(1);

  studio.run(true);
  await flushPromises();
  w.unmount();
  expect(asked('devtools.cancel')).toEqual([asked('devtools.convert')[0], asked('devtools.convert')[2]]);
  vi.unstubAllGlobals();
});
