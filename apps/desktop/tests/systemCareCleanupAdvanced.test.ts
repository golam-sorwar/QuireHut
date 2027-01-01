import { mount, flushPromises } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import type { CareItem } from '@/bindings/CareItem';
import CacheReview from '@/components/system-care/cleanup/CacheReview.vue';
import { cacheImpact } from '@/lib/system-care/cleanup/impact';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));

const day = 86_400_000;
const now = Date.now();
const cache: CareItem = {
  id: 'first',
  source: 'npm downloads',
  name: 'Item 1',
  bytes: 60,
  keeper: null,
  modified: now - 120 * day,
  decision: {
    eligible: true,
    suggested: false,
    reversible: true,
    destination: 'recovery',
    reason: 'Review first.',
    group: 'packages',
    discardable: true,
    typed: true,
  },
};
const other: CareItem = { ...cache, id: 'second', name: 'Item 2', bytes: 40, modified: now - 40 * day };
const ctx = { tabId: 'test', revision: 1, visible: true, busy: false, error: '', snapshot: null, folder: null };

it('keeps offline dependencies outside a move by default and never reselects an unlocked source', async () => {
  read.mockResolvedValue({ items: [cache, other], plan: 'fixture', sources: [], skipped: 0, limited: false });
  const review = mount(CacheReview, { props: { context: ctx } });
  await review.get('[data-testid=sc-caches]').trigger('click');
  await flushPromises();
  const options = () =>
    review.findAll<HTMLInputElement>('[data-testid=sc-clean-item]').map((el) => [el.element.disabled, el.element.checked]);
  expect(options()).toEqual([
    [true, false],
    [true, false],
  ]);
  const offline = review.get('[data-testid=sc-protect-downloads]');
  await offline.setValue(false);
  await review.get('[data-testid=sc-cache-group]').trigger('click');
  expect(options()).toEqual([
    [false, true],
    [false, true],
  ]);
  await review.get('select').setValue('90');
  expect(options()).toEqual([
    [false, true],
    [true, false],
  ]);
  await offline.setValue(true);
  await offline.setValue(false);
  expect(options()).toEqual([
    [false, false],
    [true, false],
  ]);
  expect(review.get('[data-testid=sc-clean-preview]').attributes('disabled')).toBeDefined();
  review.unmount();
});

it('excludes a protected browser profile without selecting or blocking another', async () => {
  const items = [
    { ...cache, source: 'Edge · Default' },
    { ...other, source: 'Edge · Profile 1' },
  ];
  read.mockResolvedValue({ items, plan: 'fixture', sources: [], skipped: 0, limited: false });
  const review = mount(CacheReview, { props: { context: ctx, browser: true } });
  await review.get('[data-testid=sc-browser-cache]').trigger('click');
  await flushPromises();
  for (const el of review.findAll('[data-testid=sc-cache-group]')) await el.trigger('click');
  await review.get('[data-testid=sc-protect-source]').trigger('click');
  expect(review.get('[data-testid=sc-clean-item]').attributes('disabled')).toBeDefined();
  await review.get('[data-testid=sc-clean-preview]').trigger('click');
  expect(review.get('[data-testid=sc-clean-summary]').text()).toContain('Item 2');
  expect(review.get('[data-testid=sc-clean-summary]').text()).not.toContain('Item 1');
  review.unmount();
});

it('counts protected bytes once when both a date and a source exclude an item', () => {
  const reading = cacheImpact(
    [cache, other, { ...other, source: 'Preview', modified: 0 }],
    new Set(['npm downloads']),
    true,
    90,
    now,
  );
  expect(reading.protectedBytes).toBe(140);
  expect(reading.blocked.size).toBe(3);
  expect(reading.groups.flatMap((group) => group.indices)).toEqual([]);
});
