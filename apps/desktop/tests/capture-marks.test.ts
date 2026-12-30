import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import CardWindow from '@/capture/card/CardWindow.vue';
import PinWindow from '@/capture/pins/PinWindow.vue';

const heard = vi.hoisted(() => new Map<string, (event: { payload: unknown }) => void>());
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (name: string, run: (event: { payload: unknown }) => void) => {
    heard.set(name, run);
    return () => heard.delete(name);
  }),
}));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  native: true,
  nativePinAct: vi.fn(async () => undefined),
  nativeCardAct: vi.fn(async () => true),
}));

vi.mock('@/lib/clip', () => ({ mediaUrl: (handle: string) => '/ffmedia/' + handle }));

beforeEach(() => heard.clear());

it('drops the uncovered picture of an open pin as soon as a cover is saved', async () => {
  const w = mount(PinWindow, { props: { token: 'a', take: 'shot-1', width: 400, height: 200 } });
  await vi.waitFor(() => expect(heard.has('capture-marks')).toBe(true));
  const before = w.get('img').element;
  heard.get('capture-marks')!({ payload: 'another' });
  await flushPromises();
  expect(w.get('img').element).toBe(before);
  heard.get('capture-marks')!({ payload: 'shot-1' });
  await flushPromises();
  expect(w.get('img').element).not.toBe(before);
  expect(w.get('img').attributes('src')).toContain('take/shot-1/picture?v=1');
  await w.get('img').trigger('error');
  expect(w.find('img').exists()).toBe(false);
  w.unmount();
});

it('drops the uncovered picture of an open card as soon as a cover is saved', async () => {
  const take = '0123456789abcdef0123456789abcdef';
  window.history.replaceState(null, '', `?window=capture-card&take=${take}&title=Shop&width=400&height=200`);
  const w = mount(CardWindow);
  await vi.waitFor(() => expect(heard.has('capture-marks')).toBe(true));
  const before = w.get('img').element;
  heard.get('capture-marks')!({ payload: take });
  await flushPromises();
  expect(w.get('img').element).not.toBe(before);
  expect(w.get('img').attributes('src')).toContain(`take/${take}/preview?v=1`);
  w.unmount();
});
