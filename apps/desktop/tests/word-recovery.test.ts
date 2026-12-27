import { mount, flushPromises } from '@vue/test-utils';
import { it, expect, vi } from 'vitest';
import { ref } from 'vue';
import { useWordRecovery } from '@/words/recovery';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', () => ({ call }));
vi.mock('@/lib/store', () => ({ settings: { keepUnsaved: true } }));
it('offers a previous document and clears the queued write after saving', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  const old = { revision: 'a', blocks: [{ text: 'বাংলা' }], index: 0, draft: '' };
  const restore = vi.fn(),
    current = ref<typeof old | null>(null);
  call.mockResolvedValueOnce(old).mockResolvedValue(true);
  let recovery!: ReturnType<typeof useWordRecovery>;
  const wrapper = mount({
    setup: () => {
      recovery = useWordRecovery({ id: 'doc' }, () => current.value, restore);
      return recovery;
    },
    template: '<p>{{available}}</p>',
  });
  await flushPromises();
  expect(wrapper.text()).toBe('true');
  expect(restore).not.toHaveBeenCalled();
  recovery.resume();
  expect(restore).toHaveBeenCalledWith(old);
  current.value = { ...old, draft: 'مرحبا' };
  await vi.advanceTimersByTimeAsync(2500);
  await flushPromises();
  expect(call.mock.calls.at(-1)?.[1].params.snapshot.draft).toBe('مرحبا');
  current.value = { ...old, draft: 'pending' };
  await wrapper.vm.$nextTick();
  recovery.discard();
  await vi.advanceTimersByTimeAsync(2600);
  await flushPromises();
  expect(call.mock.calls.at(-1)?.[1].params.act).toBe('clear');
  wrapper.unmount();
  vi.useRealTimers();
});
it('gives concurrent unsaved Word tabs independent checkpoints and reuses a released slot', async () => {
  call.mockReset().mockResolvedValue(null);
  const start = (id: string) => mount({ setup: () => useWordRecovery({ id }, () => null, vi.fn()), template: '<p/>' });
  const a = start('a'),
    b = start('b');
  await flushPromises();
  const slots = () => call.mock.calls.filter(([, a]) => a.params.act === 'read').map(([, a]) => a.params.slot);
  expect(slots()).toEqual([0, 1]);
  a.unmount();
  await flushPromises();
  const c = start('c');
  await flushPromises();
  expect(slots()).toEqual([0, 1, 0]);
  c.unmount();
  b.unmount();
});
