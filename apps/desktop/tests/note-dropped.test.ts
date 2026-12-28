import { afterEach, expect, it, vi } from 'vitest';
import { effectScope, ref } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<object>()), call }));
const { dropped } = await import('@/lib/store');
const { useDropped } = await import('@/notes/write/dropped');
const file = (name: string, handle: string | null = name) => ({ name, handle }) as unknown as OpenedFile;
afterEach(() => call.mockReset());

it('puts pictures into the text, links other files and names what it could not use', async () => {
  const visible = ref(false),
    put = vi.fn(),
    link = vi.fn<(raw: string) => boolean>(() => true),
    said = vi.fn(),
    scope = effectScope();
  let done: Promise<void> | undefined;
  scope.run(() => useDropped(visible, { open: () => true, run: (act) => (done = act()), put, link, said }));
  expect(dropped.value).toBe(null);
  visible.value = true;
  await Promise.resolve();
  call.mockImplementation(async (name: string, args: { ask?: { handle: string }; handle?: string }) => {
    if (name === 'notebook' && args.ask!.handle.startsWith('bad')) throw new Error('no');
    return name === 'notebook' ? 'assets/a.png' : name === 'linkFile' ? 'id' : null;
  });
  dropped.value!([file('a [x](y).PNG'), file('bad.jpg'), file('table.csv'), file('gone.txt', null)]);
  await done;
  expect(put.mock.calls).toEqual([['![a x (y)](assets/a.png)']]);
  expect(JSON.parse(link.mock.calls[0]![0])).toMatchObject({ version: 1, id: 'id', name: 'table.csv' });
  expect(link).toHaveBeenCalledTimes(1);
  expect(said.mock.calls[0]![0]).toMatch(/^Not added: bad\.jpg, gone\.txt\. /);
  expect(call).toHaveBeenCalledWith('forget', { handles: ['a [x](y).PNG', 'bad.jpg', 'table.csv'] });
  visible.value = false;
  await Promise.resolve();
  expect(dropped.value).toBe(null);
  scope.stop();
});
