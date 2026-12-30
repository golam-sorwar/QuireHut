import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { cardFromSearch } from '@/capture/card/card';
import CardWindow from '@/capture/card/CardWindow.vue';

const bridge = vi.hoisted(() => ({ act: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  nativeCardAct: bridge.act,
}));

const TAKE = '00000000000000000000000000000001';
let w: VueWrapper;

beforeEach(() => {
  bridge.act.mockReset().mockResolvedValue(true);
  window.history.replaceState(null, '', `/?window=capture-card&take=${TAKE}&title=Made%20up&width=800&height=600`);
  w = mount(CardWindow, { attachTo: document.body });
});
afterEach(() => {
  w.unmount();
  window.history.replaceState(null, '', '/');
});

it('reads a capture from its address and refuses a path', () => {
  expect(cardFromSearch(`?take=${TAKE}&title=Made%20up&width=800&height=600`)).toEqual({
    take: TAKE,
    title: 'Made up',
    width: 800,
    height: 600,
  });
  expect(cardFromSearch('?take=../secret.png')).toBeNull();
});

it('offers every picture action and names the capture', async () => {
  expect(w.text()).toContain('Made up');
  expect(w.text()).toContain('800 × 600');
  expect(w.findAll('.actions button').map((b) => b.text())).toEqual(['Copy', 'Save', 'Mark', 'Pin', 'Text', 'Discard']);
  await w.findAll('.actions button')[2]!.trigger('click');
  expect(bridge.act).toHaveBeenLastCalledWith({ action: 'mark', take: TAKE });
});

it('says when an action did not work', async () => {
  bridge.act.mockResolvedValueOnce(false);
  await w.findAll('.actions button')[0]!.trigger('click');
  await flushPromises();
  expect(w.get('[role="alert"]').text()).toBe('Copy did not work. The picture is still in the library.');
});

it('tells the program when it is in use, and never closes by itself', async () => {
  vi.useFakeTimers();
  await w.get('section').trigger('pointerenter');
  await w.get('section').trigger('focusin');
  await vi.advanceTimersByTimeAsync(60_000);
  await w.get('section').trigger('pointerleave');
  expect(bridge.act.mock.calls.map(([ask]) => ask.action)).toEqual(['hover', 'focus', 'leave']);
  await w.get('section').trigger('keydown', { key: 'Escape' });
  expect(bridge.act).toHaveBeenLastCalledWith({ action: 'close', take: TAKE });
  vi.useRealTimers();
});
