import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { CareActivity } from '@/bindings/CareActivity';
import type { CareVitals } from '@/bindings/CareVitals';
import PerformancePanel from '@/components/system-care/performance/PerformancePanel.vue';
import type { SystemCareContext } from '@/lib/system-care/contract';
import {
  activitySummary,
  explainComparison,
  family,
  rankActivity,
  slowdown,
  suggestion,
  timelineValues,
} from '@/lib/system-care/performance/insights';
import { sampleInterval, type Sample } from '@/lib/system-care/performance/monitor';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));
enableAutoUnmount(afterEach);
afterEach(() => {
  read.mockReset();
  vi.useRealTimers();
});

const context: SystemCareContext = {
  tabId: 'test',
  revision: 1,
  visible: true,
  busy: false,
  error: '',
  snapshot: null,
  folder: null,
};
function activity(at: number, cpu = 12): CareActivity {
  return {
    observedAt: at,
    elapsedMs: 450,
    partial: true,
    entries: [
      { name: 'Photo', instances: 1, memoryBytes: 18, cpuPercent: cpu },
      { name: 'Edit', instances: 3, memoryBytes: 900, cpuPercent: null },
      { name: 'Idle', instances: 1, memoryBytes: null, cpuPercent: 0 },
    ],
  };
}
function sample(i: number, cpu: number, overrides: Partial<CareVitals> = {}): Sample {
  return {
    speed: 'eco',
    waiting: i,
    vitals: {
      cpuTicks: [cpu, 100 * i],
      observedAt: sampleInterval * i,
      platform: 'linux',
      scratchFree: 5000,
      scratchMissing: false,
      unsavedCount: 0,
      activeCount: 0,
      draftCount: 0,
      reservedMemoryMiB: 0,
      encoderSlots: 0,
      onBattery: null,
      freeMemoryMiB: 2000 - i * 10,
      cores: 4,
      running: 0,
      taskLimit: 2,
      memoryLimitMiB: 1024,
      encoderLimit: 1,
      ...overrides,
    },
  };
}
describe('Running apps', () => {
  it('distinguishes zero from unavailable and compares only the same name', () => {
    const before = activity(2);
    const after = activity(3, 30);
    const load = rankActivity(after, before, 'cpuPercent', '');
    expect(load.map((r) => r.entry.name)).toEqual(['Photo', 'Idle', 'Edit']);
    expect(load.map((r) => r.width)).toEqual([30, 0, null]);
    expect(load[0]?.previous).toBe(12);
    expect(rankActivity(after, before, 'memoryBytes', '')[0]?.entry.name).toBe('Edit');
    expect(rankActivity(after, before, 'instances', '  phO ')).toHaveLength(1);
    expect(after.entries[1]?.name).toBe('Edit');
  });
  it('inspects on demand, compares two readings, filters and hands off a startup review', async () => {
    read.mockResolvedValueOnce(activity(1)).mockResolvedValueOnce(activity(2, 32));
    const panel = mount(PerformancePanel, { props: { context } });
    expect(read).not.toHaveBeenCalled();
    await panel.get('[data-testid="sc-task-processes"]').trigger('click');
    await flushPromises();
    expect(read.mock.calls).toEqual([['careActivity']]);
    expect(panel.text()).toContain('Partial list');
    await panel.get('[data-testid="sc-process-check"]').trigger('click');
    await flushPromises();
    expect(panel.get('[data-testid="sc-process-change"]').text()).toContain('12% → 32%');
    await panel.get('[data-testid="sc-process-memoryBytes"]').trigger('click');
    expect(panel.get('.ranking button').text()).toContain('Edit');
    await panel.get('input[type="search"]').setValue('picnic');
    expect(panel.text()).toContain('No names match');
    await panel.get('input[type="search"]').setValue('idl');
    expect(panel.get('.ranking button').text()).toContain('Idle');
    await panel.get('.detail button').trigger('click');
    expect(panel.emitted('request')).toEqual([[{ type: 'inventory', kind: 'startup' }]]);
    await panel.setProps({ context: { ...context, visible: false } });
    expect(panel.find('.ranking').exists()).toBe(false);
  });
  it('drops late process names and hides native errors', async () => {
    let finish!: (s: CareActivity) => void;
    read.mockReturnValueOnce(
      new Promise<CareActivity>((done) => {
        finish = done;
      }),
    );
    const panel = mount(PerformancePanel, { props: { context } });
    await panel.get('[data-testid="sc-task-processes"]').trigger('click');
    await panel.setProps({ context: { ...context, revision: 2 } });
    finish(activity(5));
    await flushPromises();
    expect(panel.find('.ranking').exists()).toBe(false);
    read.mockRejectedValueOnce(new Error('secret location'));
    await panel.get('[data-testid="sc-process-check"]').trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('Couldn’t read running apps');
    expect(panel.text()).not.toContain('secret location');
  });
});

describe('Slowdown evidence', () => {
  it('compares whole equal windows and never bridges missing readings, counter resets or a long gap', () => {
    const series = [sample(0, 0), sample(1, 20), sample(2, 30), sample(3, 120), sample(4, 200)];
    expect(slowdown(series, 0)).toBeNull();
    expect(slowdown(series, 2)).toMatchObject({
      count: 2,
      before: { cpu: 15, seconds: 4 },
      after: { cpu: 85, seconds: 4 },
      changed: false,
    });
    series[3]!.vitals.cpuTicks = null;
    expect(slowdown(series, 2)?.after.cpu).toBeNull();
    series[3]!.vitals.cpuTicks = [15, 300];
    expect(slowdown(series, 2)?.after.cpu).toBeNull();
    series[4]!.speed = 'fast';
    series[4]!.vitals.observedAt += 60000;
    expect(slowdown(series, 2)).toMatchObject({ changed: true, after: { memory: null, seconds: null, cpu: null } });
  });
  it('suggests a new app reading only for sustained CPU and puts a full drive first', () => {
    const list = [sample(0, 0), sample(1, 90), sample(2, 180), sample(3, 265), sample(4, 346), sample(5, 428)];
    expect(suggestion(list.slice(0, 5))).toBeUndefined();
    expect(suggestion(list)?.task).toBe('processes');
    list[5]!.vitals.cpuTicks = [426, 500];
    expect(suggestion(list)).toBeUndefined();
    list[5]!.vitals.scratchFree = 0;
    expect(suggestion(list)?.task).toBe('maintenance');
    expect(suggestion([sample(0, 0, { freeMemoryMiB: 390 })])?.task).toBe('previews');
  });
  it('keeps a run by choice and clears the comparison on refresh', async () => {
    vi.useFakeTimers({ now: 0 });
    read.mockImplementation(async () => {
      const index = read.mock.calls.length - 1;
      const cpu = index <= 2 ? index * 10 : 20 + (index - 2) * 40;
      return sample(index, cpu, { observedAt: Date.now() }).vitals;
    });
    const panel = mount(PerformancePanel, { props: { context } });
    await panel.get('[data-testid="sc-performance-start"]').trigger('click');
    await vi.advanceTimersByTimeAsync(2 * sampleInterval);
    await panel.get('[data-testid="sc-performance-stop"]').trigger('click');
    await panel.get('[data-testid="sc-keep-check"]').trigger('click');
    expect(panel.find('[data-testid="sc-comparison"]').exists()).toBe(false);
    await panel.get('[data-testid="sc-performance-again"]').trigger('click');
    await vi.advanceTimersByTimeAsync(3 * sampleInterval);
    const comparison = panel.get('[data-testid="sc-comparison"]').text();
    expect(comparison).toContain('10%');
    expect(comparison).toContain('40%');
    await panel.setProps({ context: { ...context, revision: 2 } });
    expect(panel.find('[data-testid="sc-comparison-kept"]').exists()).toBe(false);
  });
  it('switches chart and compares an earlier moment after the sample stops', async () => {
    vi.useFakeTimers({ now: 0 });
    read.mockImplementation(async () => {
      const i = read.mock.calls.length - 1;
      return sample(i, i * 25).vitals;
    });
    const panel = mount(PerformancePanel, { props: { context } });
    await panel.get('[data-testid="sc-performance-start"]').trigger('click');
    await vi.advanceTimersByTimeAsync(2 * sampleInterval);
    await panel.get('[data-testid="sc-performance-stop"]').trigger('click');
    await panel.get('[data-testid="sc-chart-memory"]').trigger('click');
    await panel.get('.loads button').trigger('keydown', { key: 'ArrowRight' });
    expect(panel.get('[data-testid="sc-performance-memory"]').text()).toContain('MiB');
    await panel.get('[data-testid="sc-compare-here"]').trigger('click');
    expect(panel.get('[data-testid="sc-slowdown"]').text()).toContain('25%');
    expect(read).toHaveBeenCalledTimes(3);
  });
});

describe('Shared performance timeline', () => {
  it('keeps disk, power, processor and memory aligned and leaves missing readings blank', () => {
    const series = [
      sample(0, 0, { scratchFree: 0, onBattery: true }),
      sample(1, 33, { scratchFree: 900, onBattery: false }),
      sample(2, 34, { scratchMissing: true, freeMemoryMiB: null }),
    ];
    expect(timelineValues(series)).toMatchObject({
      cpu: [null, 33, 1],
      storage: [0, 900, null],
      power: [1, 2, null],
      memory: [2000, 1990, null],
    });
    expect(explainComparison(slowdown(series, 1)!)).toContain('fell by 32 percentage points');
    series[2]!.vitals.observedAt += 60000;
    expect(explainComparison(slowdown(series, 1)!)).toContain('gap');
  });
  it('reuses a checked sample, distinguishes the host and never merges a similarly named process', async () => {
    const checked = activity(200, 62);
    checked.host = { name: 'QuireHut', instances: 1, memoryBytes: 2048, cpuPercent: 1.5 };
    checked.entries[1]!.parent = 'Photo';
    checked.entries.push({ name: 'Photo Helper', instances: 1, memoryBytes: null, cpuPercent: 1 });
    expect(family(checked, 'Edit').map((r) => r.name)).toEqual(['Photo', 'Edit']);
    expect(activitySummary(checked)).toContain('Photo used more than half');
    const panel = mount(PerformancePanel, {
      props: { context: { ...context, checkedActivity: checked, guidedTask: 'processes' } },
    });
    await flushPromises();
    expect(panel.get('[data-testid=sc-process-host]').text()).toContain('1.5% CPU');
    expect(panel.get('.family').text()).toContain('Edit');
    expect(panel.get('.family').text()).not.toContain('Photo Helper');
    expect(read).not.toHaveBeenCalled();
  });
  it('distinguishes operating system evidence from the absence of a cause', () => {
    const checked = activity(10);
    expect(activitySummary(checked)).toContain('do not explain');
    expect(activitySummary({ ...checked, ioStallPercent: 2 })).toContain('input or output');
    expect(activitySummary({ ...checked, memoryStallPercent: 2 })).toContain('memory');
    expect(activitySummary({ ...checked, thermalPressure: 'High' })).toContain('thermal pressure');
  });
});
