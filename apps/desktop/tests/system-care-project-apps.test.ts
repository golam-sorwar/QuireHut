import { enableAutoUnmount, mount, flushPromises } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import type { AppsInventory } from '@/bindings/AppsInventory';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { compareInventory, startTrial, trialEvidence } from '@/lib/system-care/apps/inventory';
import AppInventoryReview from '@/components/system-care/apps/AppInventoryReview.vue';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));
enableAutoUnmount(afterEach);
afterEach(() => {
  read.mockReset();
  vi.useRealTimers();
});
const context: SystemCareContext = {
  tabId: 'desk',
  visible: true,
  revision: 1,
  busy: false,
  error: '',
  snapshot: null,
  folder: null,
};
function inventory(names: string[], at: number, label = 'Autostart'): AppsInventory {
  return {
    observedAt: at,
    sources: [
      {
        kind: 'startup',
        account: true,
        label,
        skipped: 0,
        state: 'checked',
        entries: names.map((name) => ({ token: 'private-' + name, name, version: null, modified: 100 })),
      },
    ],
  };
}

it.each(['Launch agents', 'Startup shortcuts', 'Autostart'])('matches only a fresh, complete login source · %s', (label) => {
  const at = Date.now();
  const before = inventory(['Atlas'], at, label);
  const trial = startTrial(compareInventory(before, null)[0]!, before)!;
  const after = at + 100_000;
  expect(trialEvidence(trial, before)).toBe('pending');
  expect(trialEvidence(trial, inventory([], after, label))).toBe('absent');
  expect(trialEvidence(trial, inventory(['Atlas'], after, label))).toBe('present');
  const current = inventory(['Atlas'], after, label);
  current.sources[0]!.entries[0]!.modified = 200;
  expect(trialEvidence(trial, current)).toBe('changed');
  current.sources[0]!.skipped = 1;
  expect(trialEvidence(trial, current)).toBe('uncertain');
  expect(trialEvidence(trial, inventory(['Atlas', 'Atlas'], after, label))).toBe('uncertain');
  expect(trialEvidence(trial, inventory(['Atlas'], after, 'Different'))).toBe('uncertain');
  const backup = inventory(['Nightly Backup'], at, label);
  expect(startTrial(compareInventory(backup, null)[0]!, backup)).toBeUndefined();
});

it('rechecks the original login choice without changing a switch or exposing the token', async () => {
  const ctx = { ...context, guidedTask: 'startup', checkedApps: inventory(['Atlas'], 100) };
  const panel = mount(AppInventoryReview, { props: { context: ctx } });
  await flushPromises();
  await panel.get('[data-testid=sc-try-login]').trigger('click');
  read.mockResolvedValueOnce(inventory([], Date.now() + 10000));
  await panel.get('[data-testid=sc-recheck-login]').trigger('click');
  await flushPromises();
  expect(panel.get('[data-testid=sc-login-evidence]').text()).toContain('No matching registration');
  expect(panel.html()).not.toContain('private-Atlas');
  expect(read.mock.calls).toEqual([['careApps']]);
});

async function startWatch() {
  vi.useFakeTimers();
  read.mockResolvedValueOnce(inventory(['Atlas'], 100));
  const panel = mount(AppInventoryReview, { props: { context: { ...context, guidedTask: 'watch' } } });
  await flushPromises();
  await panel.get('[data-testid=sc-install-before]').trigger('click');
  await flushPromises();
  await panel.get('[data-testid=sc-install-watch]').trigger('click');
  return panel;
}
it('checks only after opt-in and stops on a confirmed change', async () => {
  const panel = await startWatch();
  const unknown = inventory(['Atlas', 'Zephyr'], 200);
  unknown.sources[0]!.skipped = 1;
  read.mockResolvedValueOnce(unknown).mockResolvedValueOnce(inventory(['Atlas', 'Zephyr'], 300));
  expect(read).toHaveBeenCalledTimes(1);
  await vi.advanceTimersByTimeAsync(30_000);
  expect(panel.get('[aria-label="Differences by type"]').text()).toContain('1 uncertain');
  expect(panel.find('[data-testid=sc-install-stop]').exists()).toBe(true);
  await vi.advanceTimersByTimeAsync(30_000);
  expect(panel.get('[aria-label="Differences by type"]').text()).toContain('1 new');
  expect(panel.text()).toContain('Zephyr');
  expect(panel.find('[data-testid=sc-install-stop]').exists()).toBe(false);
  await vi.advanceTimersByTimeAsync(90_000);
  expect(read.mock.calls).toEqual([['careApps'], ['careApps'], ['careApps']]);
});
it('does not overlap checks or use a late result after stopping', async () => {
  const panel = await startWatch();
  let resolve!: (value: AppsInventory) => void;
  read.mockImplementationOnce(
    () =>
      new Promise<AppsInventory>((finish) => {
        resolve = finish;
      }),
  );
  await vi.advanceTimersByTimeAsync(90_000);
  expect(read).toHaveBeenCalledTimes(2);
  await panel.get('[data-testid=sc-install-stop]').trigger('click');
  resolve(inventory(['Late'], 500));
  await flushPromises();
  expect(panel.text()).not.toContain('Late');
  expect(panel.text()).toContain('Watch stopped.');
});
it('ends automatically after at most ten foreground readings', async () => {
  const panel = await startWatch();
  read.mockResolvedValue(inventory(['Atlas'], 200));
  await vi.advanceTimersByTimeAsync(600_000);
  expect(read).toHaveBeenCalledTimes(11);
  expect(panel.find('[data-testid=sc-install-stop]').exists()).toBe(false);
});
it('keeps the first comparison but stops watching as soon as the room hides', async () => {
  const panel = await startWatch();
  await panel.setProps({ context: { ...context, guidedTask: 'watch', visible: false } });
  await vi.advanceTimersByTimeAsync(90_000);
  await panel.setProps({ context: { ...context, guidedTask: 'watch', visible: true } });
  expect(panel.find('[data-testid=sc-install-after]').exists()).toBe(true);
  expect(panel.find('[data-testid=sc-install-stop]').exists()).toBe(false);
  expect(read).toHaveBeenCalledTimes(1);
});
