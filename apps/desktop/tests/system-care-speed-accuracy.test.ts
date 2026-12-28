import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { computed, defineComponent, nextTick, ref } from 'vue';
import type { CareActivity } from '@/bindings/CareActivity';
import type { AppsInventory } from '@/bindings/AppsInventory';
import RunningApps from '@/components/system-care/performance/RunningApps.vue';
import {
  appArtwork,
  coreShare,
  groupedActivity,
  memoryMeasure,
  nativeShare,
  programCount,
  speedVerdict,
} from '@/lib/system-care/performance/accuracy';
import { speedWindow, useSpeedWindow } from '@/lib/system-care/performance/window';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', () => ({ call: read }));
enableAutoUnmount(afterEach);
afterEach(() => {
  read.mockReset();
  vi.useRealTimers();
});

function reading(i = 1, totalCpuPercent = 45): CareActivity {
  return {
    entries: [
      { name: 'Browser', cpuPercent: 6, memoryBytes: 2048, instances: 1 },
      { name: 'Browser Helper (Renderer)', parent: 'Browser', cpuPercent: 24, memoryBytes: 4096, instances: 40 },
      { name: 'Browser Helper', cpuPercent: 5, memoryBytes: 3000, instances: 1 },
    ],
    observedAt: i * 2000,
    elapsedMs: 2000,
    partial: false,
    totalCpuPercent,
    systemCpuPercent: totalCpuPercent - 35,
    cores: 10,
  };
}

describe('Speed facts', () => {
  it('groups 40 verified helpers without assigning a lookalike or mutating the source', () => {
    const sample = reading();
    const groups = groupedActivity(sample);
    expect(groups).toHaveLength(2);
    expect(groups[0]).toMatchObject({ name: 'Browser', instances: 41, cpuPercent: 30, memoryBytes: 6144 });
    expect(groups[1]?.name).toBe('Browser Helper');
    expect(sample.entries[0]!.cpuPercent).toBe(6);
    expect(programCount(sample)).toBe(42);
    sample.entries[1]!.memoryBytes = null;
    expect(groupedActivity(sample)[0]?.memoryBytes).toBeNull();
    expect(programCount({ ...sample, entries: [] })).toBeUndefined();
  });

  it('shows whole CPU, per-core units and the memory measure in use', () => {
    expect(coreShare(30, 10)).toBe('3 of 10 cores');
    expect(nativeShare('macos', 30, 10)).toContain('Activity Monitor · 300%');
    expect(nativeShare('windows', 30, 10)).toContain('Task Manager · 30%');
    expect(nativeShare('linux', 30, 10)).toContain('top · 300%');
    expect(memoryMeasure('macos')).toContain('footprint');
    expect(memoryMeasure('windows')).toContain('private working set');
    expect(memoryMeasure('linux')).toContain('PSS');
    expect(coreShare(null, 10)).toBe('Unavailable');
  });
  it('waits for ten measured seconds and requires sustained pressure for a Busy judgement', () => {
    const observe = speedWindow();
    for (let i = 1; i <= 4; i++) expect(speedVerdict(observe(reading(i, 92))).label).toBe('Checking');
    const high = observe(reading(5, 81));
    expect(speedVerdict(high)).toMatchObject({ label: 'Busy', heavy: 'Browser' });
    expect(speedVerdict(high, true).label).toBe('Working');
    expect(speedVerdict(observe(reading(6, 80))).label).toBe('Working');
    expect(speedVerdict(observe(reading(7, 95))).label).toBe('Working');
    expect(speedVerdict(observe(reading(10, 95))).label).toBe('Checking');
    expect(speedVerdict(observe({ ...reading(11), totalCpuPercent: undefined })).label).toBe('Unknown');
    expect(speedVerdict(observe(reading(12))).label).toBe('Checking');
  });
  it('does not add unrelated peaks across apps and requires more than one quarter', () => {
    const observe = speedWindow();
    for (let i = 1; i <= 4; i++) observe(reading(i));
    const last = reading(5);
    last.entries[0]!.cpuPercent = 1;
    last.entries[2]!.cpuPercent = 30;
    expect(observe(last).heavyApp).toBeUndefined();
  });
  it('keeps CPU boundaries, OS memory pressure, and thermal state separate', () => {
    expect(speedVerdict(reading(1, 49)).label).toBe('Comfortable');
    expect(speedVerdict(reading(1, 50)).label).toBe('Working');
    expect(speedVerdict(reading(1, 99)).label).toBe('Working');
    expect(speedVerdict({ ...reading(), thermalPressure: 'High' }).label).toBe('Warm');
    const memory = speedVerdict({ ...reading(), memoryPressure: true });
    expect(memory.label).toBe('Short of memory');
    expect(memory.detail).toContain('Browser');
    expect(speedVerdict({ ...reading(1, 75), systemCpuPercent: 44 }).detail).toContain('outside');
  });

  it('only associates an unambiguous installation with an app icon', () => {
    const entry = { name: 'Google Chrome', token: '1111111111111111', version: null, modified: null };
    const apps: AppsInventory = {
      observedAt: 100,
      sources: [{ label: 'Programs', kind: 'app', account: true, state: 'checked', skipped: 0, entries: [entry] }],
    };
    expect(appArtwork(apps)('chrome.exe')).toBe(entry.token);
    apps.sources[0]!.entries.push({ ...entry, token: '2222222222222222' });
    expect(appArtwork(apps)('chrome.exe')).toBe('');
  });

  it('counts all 400 programs, ranks ten and keeps everything else searchable', async () => {
    const sample = reading();
    for (let i = 0; i < 358; i++)
      sample.entries.push({ name: 'Job ' + i, instances: 1, cpuPercent: i < 20 ? 0.25 : 0, memoryBytes: 100 });
    sample.systemCpuPercent = 5;
    const context = {
      tabId: 'one',
      revision: 1,
      visible: true,
      busy: false,
      error: '',
      snapshot: null,
      folder: null,
      checkedActivity: sample,
    };
    const panel = mount(RunningApps, { props: { context } });
    await nextTick();
    expect(read).not.toHaveBeenCalled();
    expect(panel.text()).toContain('400 programs');
    expect(panel.text()).not.toContain('Partial list');
    expect(panel.findAll('.ranking .item')).toHaveLength(10);
    expect(panel.get('.rest').text()).toContain('0.8 of 10 cores');
    await panel.get('.ranking .item').trigger('click');
    expect(panel.get('.family').text()).toContain('Browser Helper (Renderer)');
    await panel.get('input').setValue('Job 350');
    expect(panel.get('.ranking .item').text()).toContain('Job 350');
    expect(panel.find('.rest').exists()).toBe(false);
  });

  const context = { tabId: 'x', visible: true, revision: 1, busy: false, folder: null, error: '', snapshot: null };
  const unknown = (i: number): CareActivity => ({ ...reading(i), totalCpuPercent: undefined, systemCpuPercent: undefined });
  const opened = '.ranking [aria-expanded="true"]';

  it('keeps a chosen app open when one reading has no new value for the whole computer', async () => {
    const panel = mount(RunningApps, { props: { context: { ...context, checkedActivity: reading(1) } } });
    await nextTick();
    await panel.setProps({ context: { ...context, checkedActivity: unknown(2) } });
    expect(panel.findAll(opened)).toHaveLength(0);
    expect(panel.get('[data-testid="sc-process-summary"]').text()).toContain('Measuring');
    expect(panel.get('.rest').text()).toContain('Measuring');
    expect(panel.get('[data-testid="sc-process-summary"]').text()).not.toContain('0%');
    await panel.get('.ranking .item').trigger('click');
    expect(panel.get('[data-testid="sc-process-change"]').text()).toContain('30% → 30%');
    await panel.setProps({ context: { ...context, checkedActivity: reading(3) } });
    expect(panel.find('[data-testid="sc-process-change"]').exists()).toBe(true);
    expect(panel.get('[data-testid="sc-process-summary"]').text()).toContain('45%');
  });

  it('opens the first app without a figure and keeps the same one open when the figure and the order change', async () => {
    let finish!: (next: CareActivity) => void;
    read.mockReturnValueOnce(new Promise((done) => (finish = done)));
    const panel = mount(RunningApps, { props: { context } });
    await nextTick();
    expect(panel.text()).toContain('Measuring processor use');
    expect(panel.find('.ranking').exists()).toBe(false);
    finish(unknown(1));
    await flushPromises();
    expect(panel.get(opened).text()).toContain('Browser');
    expect(panel.get('[data-testid="sc-process-summary"]').text()).toContain('unavailable');
    const next = reading(2);
    next.entries.push({ name: 'Editor', cpuPercent: 9, memoryBytes: 10, instances: 1 });
    next.entries[1]!.cpuPercent = 1;
    await panel.setProps({ context: { ...context, checkedActivity: next } });
    expect(panel.get('.ranking .item').text()).toContain('Editor');
    expect(panel.findAll(opened)).toHaveLength(1);
    expect(panel.get(opened).text()).toContain('Browser');
  });

  it('opens nothing else when a chosen app leaves the list, and shows it again when it returns', async () => {
    const panel = mount(RunningApps, { props: { context: { ...context, checkedActivity: reading(1) } } });
    await nextTick();
    await panel.get('.ranking .item').trigger('click');
    expect(panel.get(opened).text()).toContain('Browser');
    const without = { ...reading(2), entries: reading(2).entries.slice(2) };
    await panel.setProps({ context: { ...context, checkedActivity: without } });
    expect(panel.findAll('.ranking .item')).toHaveLength(1);
    expect(panel.findAll(opened)).toHaveLength(0);
    await panel.setProps({ context: { ...context, checkedActivity: reading(3) } });
    expect(panel.get(opened).text()).toContain('Browser');
  });

  it('cancels the watch across visibility changes and ignores delayed replies after unmount', async () => {
    vi.useFakeTimers({ now: 0 });
    const active = ref(true);
    const received = vi.fn();
    read.mockImplementation(
      () => new Promise((resolve) => setTimeout(() => resolve({ ...reading(), observedAt: Date.now() }), 2000)),
    );
    const panel = mount(
      defineComponent({
        setup() {
          useSpeedWindow(
            computed(() => active.value),
            received,
          );
          return () => null;
        },
      }),
    );
    expect(read.mock.calls).toEqual([['careSpeed']]);
    active.value = false;
    await nextTick();
    await vi.advanceTimersByTimeAsync(5000);
    expect(received).not.toHaveBeenCalled();
    active.value = true;
    await nextTick();
    await vi.advanceTimersByTimeAsync(2100);
    expect(received).toHaveBeenCalledTimes(1);
    expect(read.mock.calls).toHaveLength(3);
    panel.unmount();
    await vi.advanceTimersByTimeAsync(8000);
    expect(received).toHaveBeenCalledTimes(1);
    expect(read.mock.calls).toHaveLength(3);
  });
});
