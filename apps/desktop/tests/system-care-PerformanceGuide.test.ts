import { enableAutoUnmount, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CareVitals } from '@/bindings/CareVitals';
import PerformancePanel from '@/components/system-care/performance/PerformancePanel.vue';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { jobs, notices, settings } from '@/lib/store';
import { sampleInterval } from '@/lib/system-care/performance/monitor';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));
const context: SystemCareContext = {
  tabId: 'test',
  revision: 1,
  visible: true,
  busy: false,
  error: '',
  snapshot: null,
  folder: null,
};
const id = (name: string) => '[data-testid="sc-' + name + '"]';
const guide = async () => {
  const panel = mount(PerformancePanel, { props: { context } });
  await panel.get(id('task-protect')).trigger('click');
  return panel;
};
const measure = async (panel: Awaited<ReturnType<typeof guide>>) => {
  await panel.get(id('guide-measure')).trigger('click');
  await vi.advanceTimersByTimeAsync(4 * sampleInterval);
};
enableAutoUnmount(afterEach);
beforeEach(() => {
  vi.useFakeTimers({ now: 100000 });
  let busy = 0,
    total = 0;
  read.mockImplementation(async (name: string) => {
    if (name === 'setSettings') return null;
    if (name !== 'careVitals') throw new Error('Unexpected request');
    busy += settings.resource === 'eco' ? 25 : 75;
    total += 100;
    const vitals: CareVitals = {
      cpuTicks: [busy, total],
      observedAt: Date.now(),
      platform: 'windows',
      scratchFree: 5000,
      scratchMissing: false,
      unsavedCount: 0,
      activeCount: 1,
      draftCount: 0,
      reservedMemoryMiB: 0,
      encoderSlots: 0,
      onBattery: null,
      freeMemoryMiB: 1600,
      cores: 4,
      running: 1,
      taskLimit: 2,
      memoryLimitMiB: 1024,
      encoderLimit: 1,
    };
    return vitals;
  });
});
afterEach(() => {
  jobs.clear();
  settings.resource = 'auto';
  notices.splice(0);
  read.mockReset();
  vi.useRealTimers();
});

describe('Protect my work', () => {
  it('compares the same intent across two explicit checks without resuming paused work', async () => {
    jobs.set('paused', { job: 'paused', state: 'paused', items: [] });
    const panel = await guide();
    expect(read).not.toHaveBeenCalled();
    await measure(panel);
    expect(panel.get(id('guide-preview')).text()).toContain('Automatic → Quiet');
    expect(panel.get(id('guide-before')).text()).toContain('75%');
    expect(read.mock.calls.map((c) => c[0])).toEqual(Array(5).fill('careVitals'));
    expect(settings.resource).toBe('auto');
    await panel.get(id('guide-save')).trigger('click');
    await vi.advanceTimersByTimeAsync(0);
    expect(settings.resource).toBe('eco');
    expect(read).toHaveBeenCalledTimes(6);
    await measure(panel);
    const comparison = panel.get(id('guide-summary')).text();
    expect(comparison).toContain('75%');
    expect(comparison).toContain('25%');
    await panel.get('[aria-label="Did the interruptions ease?"] button:nth-child(2)').trigger('click');
    expect(panel.text()).toContain('restore your earlier choice');
    await panel.get(id('performance-undo')).trigger('click');
    await vi.advanceTimersByTimeAsync(0);
    expect(settings.resource).toBe('auto');
    expect(jobs.get('paused')?.state).toBe('paused');
    expect(read.mock.calls.map((c) => c[0]).filter((c) => c !== 'careVitals')).toEqual(['setSettings', 'setSettings']);
    expect(panel.find(id('guide-summary')).exists()).toBe(false);
  });
  it('drops the comparison and undo after a later settings change, even if changed back', async () => {
    const panel = await guide();
    await panel.get('[aria-label="What to protect"] button:nth-child(3)').trigger('click');
    await measure(panel);
    expect(panel.get(id('guide-preview')).text()).toContain('Automatic → Balanced');
    await panel.get(id('guide-save')).trigger('click');
    await vi.advanceTimersByTimeAsync(0);
    expect(settings.resource).toBe('balanced');
    settings.resource = 'fast';
    settings.resource = 'balanced';
    await panel.vm.$nextTick();
    expect(panel.find(id('performance-undo')).exists()).toBe(false);
    expect(panel.find(id('guide-save')).exists()).toBe(false);
    expect(read).toHaveBeenCalledTimes(6);
  });
  it('discards an old preview on refresh and stops checks when leaving', async () => {
    const panel = await guide();
    await measure(panel);
    await panel.setProps({ context: { ...context, revision: 2 } });
    expect(panel.find(id('guide-save')).exists()).toBe(false);
    await panel.get(id('guide-measure')).trigger('click');
    await vi.advanceTimersByTimeAsync(0);
    await panel.get(id('task-back')).trigger('click');
    await vi.advanceTimersByTimeAsync(8 * sampleInterval);
    expect(read).toHaveBeenCalledTimes(6);
    expect(settings.resource).toBe('auto');
  });
  it('does not report success or offer undo after a failed speed save', async () => {
    const panel = await guide();
    await measure(panel);
    read.mockRejectedValueOnce(new Error('private data'));
    await panel.get(id('guide-save')).trigger('click');
    await vi.advanceTimersByTimeAsync(0);
    expect(settings.resource).toBe('auto');
    expect(panel.text()).toContain('could not be confirmed');
    expect(panel.find(id('performance-undo')).exists()).toBe(false);
    expect(panel.find(id('guide-summary')).exists()).toBe(false);
  });
});
