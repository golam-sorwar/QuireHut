import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CareItem } from '@/bindings/CareItem';
import type { CarePlan } from '@/bindings/CarePlan';
import type { CareRecovery } from '@/bindings/CareRecovery';
import CacheReview from '@/components/system-care/cleanup/CacheReview.vue';
import type { SystemCareContext } from '@/lib/system-care/contract';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

const context: SystemCareContext = {
  tabId: 'apps',
  revision: 1,
  visible: true,
  busy: false,
  error: '',
  snapshot: null,
  folder: null,
};
const removal = 'secret-app-check';
const entry: CareItem = {
  id: 'secret-entry',
  source: 'Discord',
  name: 'Cache item abc123',
  modified: 1000,
  keeper: null,
  bytes: 42,
  decision: {
    eligible: true,
    suggested: false,
    reversible: true,
    destination: 'trash',
    reason: 'Review first.',
    group: 'other',
    discardable: false,
    typed: false,
  },
};
const plan: CarePlan = {
  plan: 'secret-cache-plan',
  items: [entry],
  skipped: 0,
  limited: false,
  sources: [{ name: entry.source, status: 'Checked', count: 1 }],
};
const batch = 'secret-move';
const field = (name: string) => `[data-testid="sc-${name}"]`;

function open(leftoverPlan?: string) {
  const panel = mount(CacheReview, { props: { context, leftoverPlan } });
  const click = async (name: string) => {
    await panel.get(field(name)).trigger('click');
    await flushPromises();
  };
  const confirmClosed = async (status: string) => {
    expect(panel.get(field('clean-confirm')).attributes('disabled')).toBeDefined();
    await panel.get(field('clean-closed')).setValue(true);
    call.mockResolvedValueOnce({ batch, outcomes: [{ ...entry, status }] });
    await click('clean-confirm');
  };
  return { panel, click, confirmClosed };
}

enableAutoUnmount(afterEach);
beforeEach(() => {
  call.mockReset().mockResolvedValue(null);
});

describe('app leftovers', () => {
  it('only checks the chosen removal and requires closed apps for both an explicit move and immediate undo', async () => {
    const { panel, click, confirmClosed } = open(removal);
    expect(call).not.toHaveBeenCalled();
    for (const name of ['caches', 'browser-cache', 'copies', 'recovery', 'discard'])
      expect(panel.find(field(name)).exists()).toBe(false);
    call.mockResolvedValueOnce(plan);
    await click('leftovers');
    expect(call).toHaveBeenCalledWith('careLeftovers', { id: expect.any(String), plan: removal });
    expect(panel.html()).not.toContain('secret-');
    expect(panel.get(field('clean-preview')).attributes('disabled')).toBeDefined();
    await panel.get(field('clean-item')).setValue(true);
    await click('clean-preview');
    expect(panel.get(field('clean-summary')).text()).toContain(entry.name);
    expect(call).toHaveBeenCalledTimes(1);
    await confirmClosed('moved');
    expect(call).toHaveBeenLastCalledWith('careApply', { plan: plan.plan, items: [entry.id] });
    expect(panel.get(field('clean-results')).text()).toContain('Moved to Recovery');
    await click('clean-undo');
    await confirmClosed('restored');
    expect(call).toHaveBeenLastCalledWith('careRestore', { batch, items: [entry.id] });
    expect(panel.get(field('clean-results')).text()).toContain('Restored');
    expect(panel.emitted('request')).toBeUndefined();
    expect(call).toHaveBeenCalledTimes(3);
  });

  it.each(['No supported cache rule', 'In use or locked', 'Unverified cache layout'])(
    'explains %s without allowing a move',
    async (status) => {
      const { panel, click } = open(removal);
      call.mockResolvedValueOnce({ ...plan, items: [], sources: [{ name: 'App cache', status, count: 0 }] });
      await click('leftovers');
      expect(panel.get('details[open]').text()).toContain(status);
      expect(panel.find(field('clean-preview')).exists()).toBe(false);
      expect(panel.find(field('discard')).exists()).toBe(false);
    },
  );

  it('cancels the old request and dismisses a late response if the removal changes', async () => {
    const { panel, click } = open(removal);
    let resolve!: (value: CarePlan) => void;
    call.mockReturnValueOnce(
      new Promise<CarePlan>((done) => {
        resolve = done;
      }),
    );
    await click('leftovers');
    const id = call.mock.calls[0]![1].id;
    await panel.setProps({ leftoverPlan: 'secret-other' });
    expect(call).toHaveBeenLastCalledWith('cancelSystemCare', { id });
    resolve(plan);
    await flushPromises();
    expect(call).toHaveBeenLastCalledWith('careDismiss', { plan: plan.plan });
    expect(panel.html()).not.toContain(entry.name);
    expect(panel.find(field('clean-preview')).exists()).toBe(false);
  });

  it('drops the preview and confirmation when switching to another app', async () => {
    const { panel, click } = open(removal);
    call.mockResolvedValueOnce(plan);
    await click('leftovers');
    await panel.get(field('clean-item')).setValue(true);
    await click('clean-preview');
    await panel.get(field('clean-closed')).setValue(true);
    await panel.setProps({ leftoverPlan: '' });
    expect(call).toHaveBeenLastCalledWith('careDismiss', { plan: plan.plan });
    expect(panel.find('[role="dialog"]').exists()).toBe(false);
    expect(panel.get(field('leftovers')).attributes('disabled')).toBeDefined();
    expect(panel.html()).not.toContain(entry.name);
  });

  it('labels leftovers in Recovery and never offers permanent deletion', async () => {
    const { panel, click, confirmClosed } = open();
    const records: CareRecovery = {
      unavailable: 0,
      released: 0,
      batches: [{ batch, cache: false, leftover: true, when: 2000, items: [entry] }],
    };
    call.mockResolvedValueOnce(records);
    await click('recovery');
    expect(panel.get('.batch summary').text()).toContain('App leftovers');
    expect(panel.find(field('discard')).exists()).toBe(false);
    await click('restore');
    await confirmClosed('restored');
    expect(call).toHaveBeenLastCalledWith('careRestore', { batch, items: [entry.id] });
    expect(panel.emitted('request')).toEqual([[{ type: 'refresh' }]]);
  });
});
