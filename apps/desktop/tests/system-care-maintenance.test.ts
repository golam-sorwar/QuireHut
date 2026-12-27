import { mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { CareVitals } from '@/bindings/CareVitals';
import MaintenancePanel from '@/components/system-care/maintenance/MaintenancePanel.vue';
import { jobs, tabs, unsaved } from '@/lib/store';
import type { SystemCareContext, SystemCareSnapshot } from '@/lib/system-care/contract';
import {
  assessCapacity,
  estimate,
  freshness,
  plan,
  previewReview,
  previewWeek,
  type PeakDemand,
} from '@/lib/system-care/maintenance/model';
import { blocked, historyLimit, nextReview, observeSpace } from '@/lib/system-care/maintenance/monitor';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));

const GiB = 2 ** 30;
const now = new Date(2026, 9, 18, 12, 0).getTime();

function sample(free = 12, samePool: boolean | null = true): SystemCareSnapshot {
  return {
    observedAt: now,
    platform: 'linux',
    version: '1',
    scratchFree: free * GiB,
    scratchMissing: false,
    temporaryBytes: 3 * GiB,
    recoveryCount: 0,
    captureCount: 1,
    unsavedCount: 0,
    activeCount: 0,
    draftCount: 0,
    reservedMemoryMiB: 0,
    encoderSlots: 0,
    keepRecents: true,
    keepUnsaved: false,
    mailAutoStart: null,
    onBattery: null,
    freeMemoryMiB: null,
    cores: 4,
    folder: {
      free: free * GiB,
      samePool,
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

function context(snapshot = sample()): SystemCareContext {
  return {
    tabId: 'test',
    revision: 1,
    visible: true,
    busy: false,
    error: '',
    snapshot,
    folder: { name: 'Destination', grant: 'test-grant' },
  };
}

function vitals(overrides: Partial<CareVitals> = {}): CareVitals {
  return {
    ...sample(),
    observedAt: Date.now(),
    running: 0,
    cpuTicks: null,
    taskLimit: 2,
    memoryLimitMiB: 4096,
    encoderLimit: 1,
    ...overrides,
  };
}

describe('Scheduled maintenance checks', () => {
  const start = '[data-testid="sc-maintenance-start"]';
  const stop = '[data-testid="sc-maintenance-stop"]';
  const frequency = '[data-testid="sc-maintenance-frequency"]';
  const latest = '[data-testid="sc-maintenance-latest"]';
  const warning = '[data-testid="sc-maintenance-warning"]';
  const history = '[data-testid="sc-maintenance-history"] li';
  const minute = 60_000;

  afterEach(() => {
    read.mockReset();
    vi.useRealTimers();
    jobs.delete('paused');
    unsaved.delete('capture-in-progress');
    const index = tabs.findIndex((tab) => tab.id === 'capture-in-progress');
    if (index >= 0) tabs.splice(index, 1);
  });

  it('uses the live Mac power source only for an explicitly selected external power check', () => {
    const mac = (onBattery: boolean | null) => vitals({ platform: 'macos', onBattery });
    expect(blocked(mac(true), false)).toBe('');
    expect(blocked(mac(true), true)).toContain('Waiting for external power');
    expect(blocked(mac(null), true)).toContain('cannot be confirmed');
    expect(blocked(mac(false), true)).toBe('');
  });

  it('distinguishes a full temporary drive from missing evidence and resets consecutive counts across gaps', () => {
    const empty = { open: false, last: null };
    const full = observeSpace(empty, 0, GiB);
    expect(full.open).toBe(true);
    const recovered = observeSpace(full, GiB, GiB);
    expect(recovered.open).toBe(true);
    for (const free of [null, -1, NaN, 2 ** 53]) expect(observeSpace(recovered, free, GiB)).toEqual({ open: true, last: null });
    expect(observeSpace(recovered, GiB, GiB).open).toBe(false);
    expect(observeSpace(empty, GiB - 1, GiB).open).toBe(false);
    expect(nextReview('weekly', new Date(2026, 9, 4, 12).getTime(), now)).toBe(new Date(2026, 9, 25, 12).getTime());
  });

  it('checks on request, warns and clears after sustained evidence, and keeps only bounded session history', async () => {
    vi.useFakeTimers({ now });
    let free: number | null = GiB;
    read.mockImplementation(async () => vitals({ scratchFree: free }));
    const panel = mount(MaintenancePanel, { props: { context: context() } });
    await panel.get('[data-testid="sc-task-reminders"]').trigger('click');
    await panel.get(frequency).setValue('1');
    await vi.advanceTimersByTimeAsync(minute);
    expect(read).not.toHaveBeenCalled();
    await panel.get(start).trigger('click');
    await vi.advanceTimersByTimeAsync(0);
    expect(panel.find(warning).exists()).toBe(false);
    await vi.advanceTimersByTimeAsync(minute);
    expect(panel.get(warning).text()).toContain('Low temporary space');
    free = null;
    await vi.advanceTimersByTimeAsync(minute);
    expect(panel.get(latest).text()).toContain('Unavailable');
    expect(panel.get(warning).text()).toContain('No recent reading');
    free = 2 * GiB;
    await vi.advanceTimersByTimeAsync(minute);
    expect(panel.get(warning).text()).toContain('second reading');
    await vi.advanceTimersByTimeAsync(minute);
    expect(panel.get(latest).text()).toContain('Recovered');
    expect(panel.find(warning).exists()).toBe(false);
    await vi.advanceTimersByTimeAsync(minute * historyLimit);
    expect(panel.findAll(history)).toHaveLength(historyLimit);
    expect(read.mock.calls).toEqual(Array.from({ length: historyLimit + 5 }, () => ['careVitals']));
    expect(panel.emitted('request')).toBeUndefined();
    expect(panel.html()).not.toContain('test-grant');
    await panel.get(stop).trigger('click');
    await panel.get('[data-testid="sc-maintenance-clear"]').trigger('click');
    await vi.advanceTimersByTimeAsync(minute * 2);
    expect(panel.findAll(history)).toHaveLength(0);
    expect(read).toHaveBeenCalledTimes(historyLimit + 5);
    panel.unmount();
  });

  it('stops checks on Back and keeps the last result for review', async () => {
    vi.useFakeTimers({ now });
    read.mockImplementation(async () => vitals());
    const panel = mount(MaintenancePanel, { props: { context: context() } });
    await panel.get('[data-testid="sc-task-reminders"]').trigger('click');
    await panel.get(start).trigger('click');
    await vi.advanceTimersByTimeAsync(0);
    expect(read).toHaveBeenCalledOnce();
    await panel.get('[data-testid="sc-task-back"]').trigger('click');
    await vi.advanceTimersByTimeAsync(10 * minute);
    await panel.get('[data-testid="sc-task-reminders"]').trigger('click');
    expect(panel.find(stop).exists()).toBe(false);
    expect(panel.get(latest).text()).toContain('Checked');
    expect(read).toHaveBeenCalledOnce();
    panel.unmount();
  });

  it('defers without scanning during capture, a user pause, unsaved drafts or unconfirmed power', async () => {
    vi.useFakeTimers({ now });
    tabs.push({ kind: 'tool', id: 'capture-in-progress', tool: 'capture', files: [], title: 'Capture' });
    unsaved.set('capture-in-progress', () => true);
    const panel = mount(MaintenancePanel, { props: { context: context() } });
    await panel.get('[data-testid="sc-task-reminders"]').trigger('click');
    await panel.get('[data-testid="sc-maintenance-mains"]').setValue(true);
    await panel.get(start).trigger('click');
    await vi.advanceTimersByTimeAsync(minute * 3);
    expect(read).not.toHaveBeenCalled();
    expect(panel.findAll(history)).toHaveLength(1);
    expect(panel.get(latest).text()).toContain('Capture');
    unsaved.delete('capture-in-progress');
    jobs.set('paused', { job: 'paused', state: 'paused', items: [] });
    await vi.advanceTimersByTimeAsync(minute);
    expect(read).not.toHaveBeenCalled();
    expect(panel.get(latest).text()).toContain('Your pause stays in place');
    jobs.delete('paused');
    read
      .mockImplementationOnce(async () => vitals({ draftCount: 1 }))
      .mockImplementationOnce(async () => vitals())
      .mockImplementationOnce(async () => vitals({ onBattery: false }));
    await vi.advanceTimersByTimeAsync(minute);
    expect(panel.get(latest).text()).toContain('drafts');
    await vi.advanceTimersByTimeAsync(minute);
    expect(panel.get(latest).text()).toContain('cannot be confirmed');
    await vi.advanceTimersByTimeAsync(minute);
    expect(panel.get(latest).text()).toContain('Checked');
    expect(read.mock.calls).toEqual([['careVitals'], ['careVitals'], ['careVitals']]);
    panel.unmount();
  });

  it('waits for the local weekly time, rejects stale evidence and stops on a new scope', async () => {
    vi.useFakeTimers({ now });
    read.mockImplementation(async () => vitals({ observedAt: now }));
    const panel = mount(MaintenancePanel, { props: { context: context() } });
    await panel.get('[data-testid="sc-task-reminders"]').trigger('click');
    await panel.get(frequency).setValue('weekly');
    expect(panel.get(start).attributes('disabled')).toBeDefined();
    await panel.get('[data-testid="sc-maintenance-first"]').setValue('2026-10-18T12:03');
    await panel.get(start).trigger('click');
    await vi.advanceTimersByTimeAsync(minute * 2);
    expect(read).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(minute);
    expect(read).toHaveBeenCalledOnce();
    expect(panel.get(latest).text()).toContain('Unavailable');
    await panel.setProps({ context: { ...context(), revision: 2 } });
    expect(panel.find(stop).exists()).toBe(false);
    await vi.advanceTimersByTimeAsync(8 * 24 * 60 * minute);
    expect(read).toHaveBeenCalledOnce();
    panel.unmount();
  });

  it('does not expose errors or keep a schedule alive while hidden', async () => {
    vi.useFakeTimers({ now });
    read.mockRejectedValueOnce(new Error('/secret/temp'));
    const panel = mount(MaintenancePanel, { props: { context: context() } });
    await panel.get('[data-testid="sc-task-reminders"]').trigger('click');
    await panel.get(start).trigger('click');
    await vi.advanceTimersByTimeAsync(0);
    expect(panel.get(latest).text()).toContain('Unavailable');
    expect(panel.text()).not.toContain('/secret/temp');
    await panel.setProps({ context: { ...context(), visible: false } });
    await panel.setProps({ context: context() });
    await vi.advanceTimersByTimeAsync(minute * 10);
    expect(read).toHaveBeenCalledOnce();
    expect(panel.find(stop).exists()).toBe(false);
    panel.unmount();
  });
});

describe('Export capacity', () => {
  const first: PeakDemand = { id: 'J1', pool: 'output', bytes: 9 * GiB, start: 0, end: 5 };
  const second: PeakDemand = { id: 'J2', pool: 'temporary', bytes: 5 * GiB, start: 4, end: 7 };
  const jobs = [first, second];
  it('only credits a new measurement and counts a duplicated rebuild once', () => {
    const rebuild: PeakDemand = { ...second, id: 'F1', bytes: 2 * GiB };
    const after = [...jobs, rebuild, { ...rebuild }];
    expect(assessCapacity(sample(), jobs, now).shortfall).toBe(2 * GiB);
    expect(assessCapacity(sample(), after, now).shortfall).toBe(4 * GiB);
    expect(assessCapacity(sample(15), after, now).shortfall).toBe(GiB);
    expect(assessCapacity(sample(), [...after, { ...rebuild, bytes: 1 }], now).shortfall).toBeNull();
  });

  it('compares simultaneous peaks by confirmed pool without pooling unrelated free space', () => {
    const serial = [first, { ...second, start: 5 }];
    expect(assessCapacity(sample(), serial, now).pools[0]?.needed).toBe(9 * GiB);
    const separate = assessCapacity({ ...sample(12, false), scratchFree: 3 * GiB }, jobs, now);
    expect(separate.pools.map((p) => p.shortfall)).toEqual([0, 2 * GiB]);
    expect(assessCapacity(sample(12, null), jobs, now)).toMatchObject({ shortfall: null, ifShared: 2 * GiB, uncertain: true });
    expect(assessCapacity(sample(12, true), plan(9 * GiB, 0, 5 * GiB, false), now).pools[0]?.needed).toBe(9 * GiB);
  });

  it('keeps stale, missing and invalid observations unknown and distinguishes a zero reading', () => {
    expect(assessCapacity(sample(), jobs, now + freshness).shortfall).toBeNull();
    expect(assessCapacity(sample(), jobs, now - 1).expired).toBe(true);
    expect(assessCapacity({ ...sample(), scratchMissing: true }, jobs, now).shortfall).toBeNull();
    expect(assessCapacity({ ...sample(), folder: null }, jobs, now).shortfall).toBeNull();
    expect(assessCapacity(sample(0), jobs, now).shortfall).toBe(14 * GiB);
    for (const value of [null, -1, Infinity, NaN, 2 ** 53]) expect(estimate(value)).toBeNull();
    expect(estimate(0.5)).toBe(GiB / 2);
  });
});

describe('Local review timing', () => {
  const due = { now, triggers: [{ kind: 'weekly', at: now }] } as const;

  it('defers one review across equivalent triggers, a missed week and an active recording', () => {
    const week = previewWeek(now, new Date(2026, 9, 11, 12).getTime());
    expect(previewReview({ now, ...week, recording: true })).toMatchObject({ state: 'deferred', missed: 1, triggers: 3 });
    expect(week.next).toEqual(new Date(2026, 9, 25, 12));
    expect(previewReview({ ...due, paused: true }).state).toBe('deferred');
    expect(previewReview({ ...due, access: 'unknown' }).state).toBe('due');
    expect(previewReview({ ...due, access: 'denied' }).reason).toContain('denied');
    expect(previewReview({ ...due, access: 'unsupported' }).reason).toContain('unsupported');
  });

  it('does not repeat a weekly check in the second occurrence of a local hour', () => {
    const early = Date.UTC(2026, 10, 1, 5, 30);
    const late = early + 3600000;
    const repeated = {
      now: late,
      triggers: [
        { kind: 'weekly', at: early, offsetMinutes: 240 },
        { kind: 'weekly', at: late, offsetMinutes: 300 },
      ],
    } as const;
    expect(previewReview(repeated).triggers).toBe(1);
    expect(previewReview({ ...repeated, previous: { at: early, state: 'confirmed' } }).triggers).toBe(0);
  });

  it('keeps interrupted work pending for comparison without a replay', () => {
    expect(previewReview({ ...due, previous: { at: now - 1, state: 'running', observationLost: true } }).state).toBe(
      'interrupted',
    );
    for (const state of ['running', 'skipped', 'confirmed'] as const) {
      expect(previewReview({ ...due, previous: { at: now, state } }).state).toBe(state);
    }
  });

  it('distinguishes impossible windows, quiet hours, uncertain duration and unknown device arrival', () => {
    const quiet = { start: 22 * 60, end: 7 * 60 };
    const window = { start: 23 * 60, end: 30 };
    expect(previewReview({ ...due, window, quiet }).nextMinute).toBeNull();
    expect(previewReview({ ...due, quiet: { start: 700, end: 760 } })).toMatchObject({ state: 'deferred', nextMinute: 760 });
    expect(previewReview({ ...due, window: { start: 700, end: 730 }, expectedMinutes: 30 })).toMatchObject({
      state: 'eligible',
      durationWarning: true,
    });
    expect(previewReview({ ...due, deviceMissing: true }).reason).toContain('unknown');
  });
});

describe('Maintenance panel', () => {
  afterEach(() => {
    vi.useRealTimers();
    jobs.delete('paused-test');
    unsaved.delete('capture-test');
    const capture = tabs.findIndex((t) => t.id === 'capture-test');
    if (capture !== -1) tabs.splice(capture, 1);
  });

  it('checks on request, warns about residual output, and invalidates a same-label drive swap', async () => {
    vi.useFakeTimers({ now });
    const panel = mount(MaintenancePanel, { props: { context: context() } });
    await panel.get('[data-testid="sc-task-space"]').trigger('click');
    const result = () => panel.get('[data-testid="sc-maintenance-result"]').text();
    await panel.get('[data-testid="sc-maintenance-output"]').setValue(8);
    await panel.get('[data-testid="sc-maintenance-temporary"]').setValue(1);
    await panel.get('[data-testid="sc-maintenance-other"]').setValue(5);
    expect(result()).not.toContain('short');
    await panel.get('form').trigger('submit');
    expect(result()).toContain('2 GiB short');
    expect(result()).toContain('one job at a time');
    await panel.get('[data-testid="sc-maintenance-overlap"]').setValue(false);
    expect(result()).not.toContain('short');
    await panel.get('form').trigger('submit');
    expect(result()).toContain('first job');
    await panel.setProps({
      context: { ...context(sample(1)), revision: 2, folder: { name: 'Destination', grant: 'second-grant' } },
    });
    expect(result()).not.toContain('Within measured space');
    expect(panel.text()).not.toContain('second-grant');
    await panel.get('form').trigger('submit');
    expect(result()).toContain('8 GiB short');
    await vi.advanceTimersByTimeAsync(freshness);
    expect(result()).toContain('Stale reading');
    expect(panel.emitted('request')).toBeUndefined();
    panel.unmount();
  });

  it('protects unsaved captures and pauses without treating every capture folder as a recording', async () => {
    vi.useFakeTimers({ now });
    const panel = mount(MaintenancePanel, { props: { context: context() } });
    await panel.get('[data-testid="sc-task-reminders"]').trigger('click');
    const timing = () => panel.get('[data-testid="sc-maintenance-timing"]').text();
    expect(timing()).toBe('eligible');
    tabs.push({ kind: 'tool', id: 'capture-test', tool: 'capture', files: [], title: 'Capture' });
    unsaved.set('capture-test', () => true);
    await panel.vm.$nextTick();
    expect(timing()).toBe('deferred');
    unsaved.delete('capture-test');
    jobs.set('paused-test', { job: 'paused-test', state: 'paused', items: [] });
    await panel.vm.$nextTick();
    expect(panel.text()).toContain('Your pause stays in place');
    expect(panel.emitted('request')).toBeUndefined();
    jobs.delete('paused-test');
    await panel.setProps({ context: context({ ...sample(), activeCount: 1 }) });
    expect(timing()).toBe('deferred');
    await panel.setProps({ context: context({ ...sample(), draftCount: 1 }) });
    expect(timing()).toBe('deferred');
    expect(panel.text()).toContain('finished copy, checked contents and a successful test restore');
    panel.unmount();
  });
});
