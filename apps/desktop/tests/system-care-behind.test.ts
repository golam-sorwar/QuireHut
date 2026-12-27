import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils';
import { it, expect, vi, afterEach } from 'vitest';
import type { AppObservation } from '@/bindings/AppObservation';
import type { AppsInventory } from '@/bindings/AppsInventory';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { assess, behindCount, guides } from '@/lib/system-care/apps/behind';
import AppInventoryReview from '@/components/system-care/apps/AppInventoryReview.vue';
const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));
enableAutoUnmount(afterEach);
afterEach(() => {
  read.mockReset();
});
const item = (name: string, more: Partial<AppObservation> = {}): AppObservation => ({
  name,
  version: null,
  modified: null,
  token: name,
  ...more,
});
const inventory = (apps: AppObservation[] = [], helpers: AppObservation[] = []): AppsInventory => ({
  observedAt: 100,
  sources: [
    { kind: 'app', label: 'Applications', account: true, state: 'checked', skipped: 0, entries: apps },
    { kind: 'startup', label: 'Login items', account: true, state: 'checked', skipped: 0, entries: helpers },
  ],
});
const context = (checkedApps: AppsInventory): SystemCareContext => ({
  visible: true,
  revision: 1,
  tabId: 'desk',
  busy: false,
  error: '',
  snapshot: null,
  folder: null,
  checkedApps,
  guidedTask: 'behind',
});
it('requires explicit ownership and a complete app reading to flag missing owners', () => {
  const helper = item('Updates', { owner: 'Notes' });
  expect(assess(inventory([item('Notes')], [helper]))[0]?.answer).toBe('fine');
  expect(assess(inventory([item('Notes', { category: 'system' })], [helper]))[0]?.answer).toBe('managed');
  const gone = inventory([], [helper]);
  expect(assess(gone)[0]?.answer).toBe('look');
  expect(behindCount(gone)).toBe(1);
  gone.sources[0]!.state = 'unavailable';
  expect(behindCount(gone)).toBe(0);
  expect(assess(inventory([item('Updates')], [item('Updates')]))[0]?.answer).toBeUndefined();
  expect(behindCount(inventory([], [item('Loader', { owner: 'Another.app/Contents/MacOS/Holder' })]))).toBe(0);
});
it('does not count launcher duplicates or invent cloud status', () => {
  const demo = inventory([item('Paint'), item('Paint')]);
  expect(behindCount(demo)).toBe(0);
  demo.sources[0]!.entries[0]!.version = '2';
  demo.sources[0]!.entries[1]!.version = '3';
  expect(assess(demo)[0]?.action).toBe('compare');
  const help = guides('macos', demo);
  expect(help.find((g) => g.key === 'cloud')?.steps?.join(' ')).toContain('fully uploaded');
  expect(help.find((g) => g.key === 'access')?.what).toContain('only');
  expect(help.find((g) => g.key === 'management')?.answer).toBeUndefined();
});
it('offers a local comparison without invoking any action on an app', async () => {
  const apps = inventory([item('Paint', { version: '2' }), item('Paint', { version: '3' })]);
  const panel = mount(AppInventoryReview, { props: { context: context(apps) } });
  await flushPromises();
  await panel.get('[data-testid=sc-behind-action]').trigger('click');
  const compared = panel.get('[data-testid=sc-behind-steps]').text();
  expect(compared).toContain('v2');
  expect(compared).toContain('v3');
  expect(read).not.toHaveBeenCalled();
});
it('keeps a helpful page on refusal and sends only a settings request when reviewing a helper', async () => {
  const panel = mount(AppInventoryReview, { props: { context: context(inventory([], [item('Updater')])) } });
  await flushPromises();
  expect(panel.get('[data-testid=sc-behind]').text()).toContain('We don’t know who made this');
  read.mockRejectedValueOnce(Error('denied'));
  await panel.get('[data-testid=sc-behind-action]').trigger('click');
  await flushPromises();
  expect(read.mock.calls).toEqual([['careManage', { startup: true }]]);
  expect(panel.text()).toContain('Couldn’t open');
  expect(panel.find('[data-testid=sc-app-submit]').exists()).toBe(false);
});
it('an unusual app location offers reveal only, including after a filter change', async () => {
  const apps = inventory([item('Paint', { revealToken: 'private' })]);
  apps.sources[0]!.label = 'Downloads';
  const panel = mount(AppInventoryReview, { props: { context: context(apps) } });
  await flushPromises();
  await panel.get('[data-testid=sc-behind] .filters button').trigger('click');
  await panel.get('[data-testid=sc-behind-action]').trigger('click');
  expect(read.mock.calls).toEqual([['careAppReveal', { token: 'private' }]]);
  expect(panel.text()).not.toContain('private');
});
it('offers useful manual checks when the app inventory is unavailable, without requesting additional access', async () => {
  const denied = inventory([], []);
  for (const s of denied.sources) s.state = 'unavailable';
  const panel = mount(AppInventoryReview, { props: { context: context(denied) } });
  await flushPromises();
  await panel.get('[data-testid=sc-behind-guides]').trigger('click');
  await panel
    .findAll('.behind .item')
    .find((b) => b.text().includes('Cloud storage'))!
    .trigger('click');
  await panel.get('[data-testid=sc-behind-action]').trigger('click');
  expect(panel.get('[data-testid=sc-behind-steps]').text()).toContain('fully uploaded');
  expect(read).not.toHaveBeenCalled();
});
