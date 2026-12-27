import { enableAutoUnmount, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { CareMonitorStatus } from '@/bindings/CareMonitorStatus';
import MaintenancePanel from '@/components/system-care/maintenance/MaintenancePanel.vue';
import type { SystemCareContext, SystemCareSnapshot } from '@/lib/system-care/contract';
import { byteUnits } from '@/lib/format';
import { acceptMonitor, background } from '@/lib/system-care/maintenance/background';
import { historySeries, previewThresholds } from '@/lib/system-care/maintenance/history';
import { plan, freshness } from '@/lib/system-care/maintenance/model';
import { capacityOptions, readiness } from '@/lib/system-care/maintenance/readiness';

const GiB = byteUnits.GiB;
const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));
enableAutoUnmount(afterEach);
afterEach(() => {
  background.value = null;
  read.mockReset();
  vi.useRealTimers();
});
function status(): CareMonitorStatus {
  return {
    running: true,
    revision: 1,
    lowSpace: true,
    highCpu: true,
    error: false,
    settings: { enabled: true, minimumGiB: 2, cpuPercent: 90, mainsOnly: false, quiet: false, intervalMinutes: 1 },
    history: [
      { at: 600000, cpu: 95, free: GiB, reason: 'checked' },
      { at: 540000, cpu: 93, free: 0, reason: 'checked' },
      { at: 300000, cpu: null, free: 4 * GiB, reason: 'checked' },
      { at: 240000, cpu: null, free: null, reason: 'work' },
      { at: 180000, cpu: 22, free: GiB, reason: 'checked' },
    ],
  };
}
function snapshot(): SystemCareSnapshot {
  return {
    observedAt: Date.now(),
    platform: 'windows',
    version: '1',
    scratchFree: 9 * GiB,
    scratchMissing: false,
    temporaryBytes: null,
    recoveryCount: 1,
    captureCount: 0,
    unsavedCount: 0,
    activeCount: 0,
    draftCount: 0,
    reservedMemoryMiB: 0,
    encoderSlots: 0,
    keepRecents: false,
    keepUnsaved: true,
    mailAutoStart: 0,
    onBattery: true,
    freeMemoryMiB: 2048,
    cores: 4,
    folder: {
      free: 9 * GiB,
      samePool: true,
      logical: 0,
      allocated: 0,
      files: 0,
      directories: 0,
      skipped: 0,
      linked: 0,
      truncated: false,
      rows: [],
    },
  };
}
const context = (): SystemCareContext => ({
  tabId: 'test',
  revision: 1,
  visible: true,
  busy: false,
  error: '',
  snapshot: snapshot(),
  folder: { name: 'example', grant: 'private-grant' },
});
describe('Maintenance history', () => {
  it('distinguishes gaps and deferrals from usable readings, preserving a full drive', () => {
    const s = status();
    const disk = historySeries(s.history, 'space', s.settings);
    expect(disk).toMatchObject({ gapCount: 1, skipped: 1, measured: 4, crossed: 3, episodes: 2, longest: 2 });
    expect(disk.points[3]?.value).toBe(0);
    expect(disk.points[1]?.value).toBeNull();
    expect(historySeries(s.history, 'cpu', s.settings)).toMatchObject({ measured: 3, crossed: 2, episodes: 1, longest: 2 });
    expect(s.history[0]?.at).toBe(600000);
  });
  it('ignores a vacant observation when previewing new thresholds', () => {
    const { settings, history } = status();
    expect(previewThresholds(history, settings, { ...settings, cpuPercent: 94, minimumGiB: 1 })).toEqual([
      { label: 'Low space', hits: 1, total: 4 },
      { label: 'High CPU', hits: 1, total: 3 },
    ]);
    expect(previewThresholds(history, settings, { ...settings, cpuPercent: 0 })).toEqual([]);
  });
  it('detects repeated deferrals only when the cadence holds', () => {
    const { history, settings } = status();
    const missed = history.slice(0, 3).map((r, i) => ({ ...r, reason: 'quiet', at: (4 - i) * 60000 }));
    expect(historySeries(missed, 'cpu', settings).repeated).toBe('quiet');
    missed[0]!.at += 120000;
    expect(historySeries(missed, 'cpu', settings).repeated).toBeNull();
  });
  it('explores historical readings and previews changes without altering the schedule', async () => {
    acceptMonitor(status());
    const w = mount(MaintenancePanel, { props: { context: context() } });
    await w.get('[data-testid="sc-task-monitor"]').trigger('click');
    const chart = w.get('[data-testid="sc-warning-trend"]');
    expect(chart.text()).toContain('4 readings');
    await chart.get('.switch button:last-child').trigger('click');
    expect(chart.text()).toContain('3 readings');
    await chart.get('.bars button:nth-child(2)').trigger('click');
    expect(chart.text()).toContain('Waiting for active jobs');
    await chart.get('.care-actions:last-child button').trigger('click');
    expect(w.emitted('request')).toEqual([[{ type: 'navigate', section: 'performance' }]]);
    await w.get('[data-testid="sc-background-edit"]').trigger('click');
    await w.get('[data-testid="sc-background-maximum"]').setValue(94);
    expect(w.get('[data-testid="sc-threshold-preview"]').text()).toContain('1 of 3');
    expect(read).not.toHaveBeenCalled();
    expect(background.value?.settings.cpuPercent).toBe(90);
  });
});
describe('Readiness and capacity', () => {
  it('considers the remaining temporary demand when suggesting a different target', () => {
    vi.useFakeTimers();
    const s = snapshot();
    expect(capacityOptions(s, plan(7 * GiB, 2 * GiB, 4 * GiB, true), Date.now())?.remaining).toBe(0);
    expect(capacityOptions(s, plan(2 * GiB, 12 * GiB, 0, true), Date.now())?.move).toContain('3 GiB');
    expect(capacityOptions(s, plan(2 * GiB, 12 * GiB, 0, true), Date.now() + freshness)).toBeNull();
    const work = { busy: false, paused: false, capture: true, unsaved: false };
    expect(readiness(s, 'capture', work).action).toContain('Save');
    expect(readiness(s, 'capture', { ...work, capture: false }).action).toContain('power');
  });
  it('does not present a stale reading as readiness and allows an explicit refresh', async () => {
    vi.useFakeTimers();
    const w = mount(MaintenancePanel, { props: { context: context() } });
    await w.get('[data-testid="sc-task-ready"]').trigger('click');
    expect(w.get('[data-testid="sc-readiness-advice"]').text()).toContain('power');
    await w.get('[data-testid="sc-ready-leave"]').trigger('click');
    expect(w.get('[data-testid="sc-readiness-advice"]').text()).toContain('saved results');
    await vi.advanceTimersByTimeAsync(freshness);
    expect(w.find('[data-testid="sc-readiness-advice"]').exists()).toBe(false);
    await w.get('[data-testid="sc-ready-refresh"]').trigger('click');
    expect(w.emitted('request')).toEqual([[{ type: 'refresh' }]]);
    expect(read).not.toHaveBeenCalled();
  });
  it('can compare a single job without increasing actual free space', async () => {
    const w = mount(MaintenancePanel, { props: { context: context() } });
    await w.get('[data-testid="sc-task-space"]').trigger('click');
    for (const [name, value] of [
      ['output', 7],
      ['temporary', 2],
      ['other', 4],
    ] as const)
      await w.get('[data-testid="sc-maintenance-' + name + '"]').setValue(value);
    await w.get('form').trigger('submit');
    expect(w.get('[data-testid="sc-alone-estimate"]').text()).toContain('fits');
    await w.get('[data-testid="sc-alone"]').trigger('click');
    await w.vm.$nextTick();
    expect(w.get('[data-testid="sc-maintenance-result"]').text()).toContain('Only the first job');
    expect(w.emitted('request')).toBeUndefined();
  });
});
