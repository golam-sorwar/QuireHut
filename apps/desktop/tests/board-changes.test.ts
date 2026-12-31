import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { computed, defineComponent, ref } from 'vue';
import { tabVisible } from '@/lib/shortcuts';
import { useTasks } from '@/notes/board/notebook';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
beforeEach(() => {
  vi.useFakeTimers();
  call.mockImplementation((name: string) => Promise.resolve(name === 'notebook' ? { notes: [], deleted: [], facts: {} } : []));
});
afterEach(() => {
  vi.useRealTimers();
  call.mockReset();
});

it('reads the notebook again when a file changes, and later when the tab was hidden, but not on a clock', async () => {
  const shown = ref(true);
  const lists = () => call.mock.calls.filter(([name, ask]) => name === 'notebook' && ask.ask.act === 'list').length;
  const w = mount(
    defineComponent(() => {
      useTasks(() => {});
      return () => null;
    }),
    { global: { provide: { [tabVisible as symbol]: computed(() => shown.value) } } },
  );
  await flushPromises();
  expect(lists()).toBe(1);
  await vi.advanceTimersByTimeAsync(60_000);
  expect(lists()).toBe(1);

  window.dispatchEvent(new Event('notebook-changed'));
  await flushPromises();
  expect(lists()).toBe(2);

  shown.value = false;
  await flushPromises();
  window.dispatchEvent(new Event('notebook-changed'));
  window.dispatchEvent(new Event('notebook-changed'));
  await flushPromises();
  expect(lists()).toBe(2);
  shown.value = true;
  await flushPromises();
  expect(lists()).toBe(3);

  // For a folder that cannot be looked through.
  await vi.advanceTimersByTimeAsync(5 * 60_000);
  expect(lists()).toBe(4);
  w.unmount();
  window.dispatchEvent(new Event('notebook-changed'));
  await vi.advanceTimersByTimeAsync(10 * 60_000);
  expect(lists()).toBe(4);
});
