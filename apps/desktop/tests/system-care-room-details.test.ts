import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { AppsInventory } from '@/bindings/AppsInventory';
import type { CareVitals } from '@/bindings/CareVitals';
import type { CareFolder } from '@/bindings/CareFolder';
import type { CareMonitorStatus } from '@/bindings/CareMonitorStatus';
import type { JobItem } from '@/bindings/JobItem';
import type { JobSnapshot } from '@/bindings/JobSnapshot';
import type { SystemCareContext, SystemCareSnapshot } from '@/lib/system-care/contract';
import { canTryLogin, compareInventory, startupFirst } from '@/lib/system-care/apps/inventory';
import { helpReport, waitingWork } from '@/lib/system-care/maintenance/guidance';
import { readiness } from '@/lib/system-care/maintenance/readiness';
import { background } from '@/lib/system-care/maintenance/background';
import { sensitiveNames } from '@/lib/system-care/privacy/sensitive';
import { busyMatches, fallingSpace, recentMoments } from '@/lib/system-care/performance/moments';
import * as store from '@/lib/store';
import { dropped } from '@/lib/store';
import AppInventoryReview from '@/components/system-care/apps/AppInventoryReview.vue';
import ShareInspection from '@/components/system-care/privacy/ShareInspection.vue';
import SensitiveNames from '@/components/system-care/privacy/SensitiveNames.vue';
import FamilyGuide from '@/components/system-care/maintenance/FamilyGuide.vue';
import BackgroundMonitor from '@/components/system-care/maintenance/BackgroundMonitor.vue';
import PerformancePanel from '@/components/system-care/performance/PerformancePanel.vue';

const read = vi.hoisted(() => vi.fn());
const copy = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));
vi.mock('@/lib/clipboard', () => ({ copyText: copy }));
enableAutoUnmount(afterEach);
afterEach(() => {
  vi.restoreAllMocks();
  read.mockReset();
  copy.mockReset();
  background.value = null;
  vi.useRealTimers();
});
const GiB = 1024 ** 3;
const folder: CareFolder = {
  free: 20 * GiB,
  samePool: true,
  logical: 1000,
  allocated: null,
  files: 4,
  directories: 1,
  skipped: 1,
  linked: 0,
  truncated: false,
  rows: ['tax-return.pdf', 'holiday.jpg', 'passport.jpeg', 'private.key', 'passwords'].map((name, i) => ({
    name,
    files: 1,
    logical: 100,
    allocated: null,
    skipped: i === 3 ? 1 : 0,
    directory: i === 4,
  })),
};
const snapshot: SystemCareSnapshot = {
  observedAt: 123,
  platform: 'linux',
  version: 'private-version',
  scratchFree: 1 * GiB,
  scratchMissing: false,
  temporaryBytes: null,
  recoveryCount: null,
  captureCount: null,
  unsavedCount: 1,
  activeCount: 0,
  draftCount: 0,
  reservedMemoryMiB: 0,
  encoderSlots: 0,
  keepRecents: true,
  keepUnsaved: true,
  mailAutoStart: null,
  onBattery: null,
  freeMemoryMiB: null,
  cores: 4,
  folder,
};
const context: SystemCareContext = { tabId: 'one', revision: 1, visible: true, busy: false, error: '', snapshot, folder: null };
const reading = (names: string[], at = 100): AppsInventory => ({
  observedAt: at,
  sources: [
    {
      kind: 'startup',
      account: true,
      label: 'Autostart',
      state: 'checked',
      skipped: 0,
      entries: names.map((name) => ({ name, modified: null, version: null, token: 'private-' + name })),
    },
  ],
});
const status = (): CareMonitorStatus => ({
  revision: 2,
  running: true,
  error: false,
  lowSpace: false,
  highCpu: false,
  settings: { enabled: true, minimumGiB: 2, cpuPercent: 90, mainsOnly: false, quiet: false, intervalMinutes: 1 },
  history: [0, 1, 2].map((n) => ({ at: 180000 - n * 60000, free: n * GiB, cpu: 20, reason: 'checked' })),
});
const job = (items: Partial<JobItem>[]) =>
  new Map<string, JobSnapshot>([
    [
      '1',
      {
        job: '1',
        state: 'running',
        items: items.map((item) => ({
          name: 'one.pdf',
          inputBytes: 64,
          state: 'queued',
          phase: '',
          done: 0,
          total: null,
          outputs: [],
          error: null,
          ...item,
        })),
      },
    ],
  ]);

describe('Startup and installation reviews', () => {
  it('orders newly observed startup entries first and excludes ambiguous, one-time and shared trials', () => {
    const before = reading(['Atlas']);
    const latest = reading(['Atlas', 'Zephyr'], 200);
    const rows = startupFirst(compareInventory(latest, before));
    expect(rows[0]?.name).toBe('Zephyr');
    expect(canTryLogin(rows[0]!)).toBe(true);
    const source = latest.sources[0]!;
    for (const patch of [{ account: false }, { skipped: 1 }, { label: 'RunOnce (32-bit)' }]) {
      expect(canTryLogin(compareInventory({ ...latest, sources: [{ ...source, ...patch }] }, null)[0]!)).toBe(false);
    }
    expect(canTryLogin(compareInventory(reading(['Atlas', 'Atlas']), null)[0]!)).toBe(false);
  });
  it('keeps an explicit baseline across room switches and compares without authorising installation', async () => {
    read.mockResolvedValueOnce(reading(['Atlas'])).mockResolvedValueOnce(reading(['Atlas', 'Zephyr'], 200));
    const ctx = { ...context, guidedTask: 'watch' };
    const panel = mount(AppInventoryReview, { props: { context: ctx } });
    await flushPromises();
    expect(read).not.toHaveBeenCalled();
    await panel.get('[data-testid=sc-install-before]').trigger('click');
    await flushPromises();
    await panel.setProps({ context: { ...ctx, visible: false } });
    await panel.setProps({ context: ctx });
    await panel.get('[data-testid=sc-install-after]').trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('Newly seen');
    expect(panel.text()).toContain('Zephyr');
    expect(read.mock.calls).toEqual([['careApps'], ['careApps']]);
  });
  it('remembers only a request for a login reminder after reopening', async () => {
    const ctx = { ...context, checkedApps: reading(['Zephyr']), guidedTask: 'startup' };
    const panel = mount(AppInventoryReview, { props: { context: ctx } });
    await flushPromises();
    await panel.get('[data-testid=sc-try-login]').trigger('click');
    await panel.get('[data-testid=sc-save-login-reminder]').trigger('click');
    await flushPromises();
    const update = read.mock.calls.find(([cmd]) => cmd === 'setSettings');
    expect(update?.[1].settings.careLoginReminder).toBe(true);
    expect(JSON.stringify(update)).not.toContain('Zephyr');
    panel.unmount();
    const reopened = mount(AppInventoryReview, { props: { context: ctx } });
    await flushPromises();
    const reminder = reopened.get('[data-testid=sc-login-reminder]');
    expect(reminder.text()).toContain('Did you miss');
    expect(reminder.text()).not.toContain('Zephyr');
    await reminder.findAll('button').at(-1)!.trigger('click');
    await flushPromises();
    expect(store.settings.careLoginReminder).toBe(false);
    delete store.settings.careLoginReminder;
  });
  it('starts a login reminder without opening settings or changing anything', async () => {
    const ctx = { ...context, checkedApps: reading(['Zephyr']), guidedTask: 'startup' };
    const panel = mount(AppInventoryReview, { props: { context: ctx } });
    await flushPromises();
    await panel.get('[data-testid=sc-try-login]').trigger('click');
    expect(panel.get('[data-testid=sc-login-trial]').text()).toContain('Did you miss Zephyr?');
    expect(read).not.toHaveBeenCalled();
  });
});

describe('Private checks', () => {
  it('recognises likely names only from the visible files, ignores folders and reports missing coverage', () => {
    expect(sensitiveNames(folder)).toMatchObject({
      partial: true,
      checked: 3,
      entries: [{ category: 'Finance' }, { category: 'Identity' }],
    });
  });
  it('limits a private check to the chosen folder and releases access before showing any name', async () => {
    read
      .mockResolvedValueOnce({ grant: 'private-token', folder: true, name: 'private-folder' })
      .mockResolvedValueOnce(snapshot)
      .mockResolvedValueOnce(null);
    const panel = mount(SensitiveNames, { props: { context } });
    expect(read).not.toHaveBeenCalled();
    await panel.get('[data-testid=sc-private-pick]').trigger('click');
    await flushPromises();
    expect(read.mock.calls.map((c) => c[0])).toEqual(['pickCareFolder', 'systemCare', 'forgetCareFolder']);
    expect(read.mock.calls[1]?.[1]).toMatchObject({ recursive: false, grant: 'private-token' });
    expect(panel.text()).toContain('2 possible matches');
    expect(panel.html()).not.toContain('passport');
    await panel.get('[aria-expanded=false]').trigger('click');
    expect(panel.text()).toContain('passport.jpeg');
    await panel.setProps({ context: { ...context, visible: false } });
    expect(panel.html()).not.toContain('passport');
  });
  it('inspects one dropped picture and always releases the handle without opening the picker', async () => {
    const photo = { handle: 'private-handle', revision: 'one', name: 'private-name', bytes: 10, info: null, error: null };
    read.mockResolvedValueOnce({ ...photo, info: { type: 'image', metadata: [], hasGps: true } }).mockResolvedValueOnce(null);
    const panel = mount(ShareInspection, { props: { context } });
    dropped.value?.([photo]);
    await flushPromises();
    expect(panel.text()).toContain('Location data');
    expect(panel.html()).not.toContain('private-');
    expect(read.mock.calls).toEqual([
      ['inspect', { handle: photo.handle }],
      ['forget', { handles: [photo.handle] }],
    ]);
    await panel.setProps({ context: { ...context, visible: false } });
    expect(dropped.value).toBeNull();
  });
  it('releases all handles on an ambiguous drop without inspecting any', async () => {
    const item = { handle: 'one', revision: 'one', name: 'private-name', bytes: 10, info: null, error: null };
    read.mockResolvedValueOnce(null);
    mount(ShareInspection, { props: { context } });
    dropped.value?.([item, { ...item, handle: 'two' }]);
    await flushPromises();
    expect(read.mock.calls).toEqual([['forget', { handles: ['one', 'two'] }]]);
  });
});

describe('Guidance from measured readings', () => {
  it('counts waiting inputs only and withholds an unreliable total', () => {
    expect(waitingWork(job([{}, { state: 'running' }, { state: 'paused', held: true }, { state: 'paused' }]))).toEqual({
      files: 2,
      bytes: 128,
      limited: false,
    });
    expect(waitingWork(job([{ inputBytes: 0 }])).bytes).toBeNull();
    expect(waitingWork(job(Array.from({ length: 300 }, () => ({}))))).toMatchObject({ limited: true, bytes: null });
  });
  it('matches active local jobs by exact name and never treats the name as a path', () => {
    const jobs = job([{}, { state: 'running' }, { state: 'completed' }]);
    expect(busyMatches('one.pdf', jobs, new Map())?.labels).toEqual(['Job 1 · File 2']);
    expect(busyMatches('one', jobs, new Map())?.labels).toEqual([]);
    expect(busyMatches('folder/one.pdf', jobs, new Map())).toBeNull();
  });
  it('warns only about consecutive valid declines and respects disabled monitors', () => {
    const input = status();
    expect(fallingSpace(input, 180000)).toMatchObject({ lost: 2 * GiB, minutes: 2 });
    expect(fallingSpace({ ...input, running: false }, 180000)).toBeNull();
    expect(fallingSpace(input, 4_000_000)).toBeNull();
    input.history[1]!.reason = 'work';
    expect(recentMoments(input, 180000)).toHaveLength(1);
    expect(fallingSpace(input, 180000)).toBeNull();
  });
  it('turns on disclosed warning defaults only by explicit request', async () => {
    const values = status();
    values.settings.enabled = false;
    values.running = false;
    background.value = values;
    read.mockResolvedValueOnce({ ...status(), revision: 3 });
    const panel = mount(BackgroundMonitor, { props: { visible: true } });
    expect(read).not.toHaveBeenCalled();
    await panel.get('[data-testid=sc-warnings-on]').trigger('click');
    await flushPromises();
    expect(read.mock.calls).toEqual([['careSetMonitor', { settings: { ...status().settings, intervalMinutes: 5 } }]]);
  });
  it('keeps equal windows of recent activity and stops collecting when hidden', async () => {
    vi.useFakeTimers({ now: 100 });
    read.mockImplementation(async (): Promise<CareVitals> => ({
      ...snapshot,
      memoryLimitMiB: 4096,
      encoderLimit: 1,
      observedAt: Date.now(),
      cpuTicks: [read.mock.calls.length * 20, read.mock.calls.length * 100],
      running: 0,
      taskLimit: 1,
    }));
    const ctx = { ...context, guidedTask: 'moments' };
    const panel = mount(PerformancePanel, { props: { context: ctx } });
    await vi.advanceTimersByTimeAsync(4100);
    expect(panel.get('[data-testid=sc-last-moments]').text()).toContain('Compared the latest two');
    await panel.setProps({ context: { ...ctx, visible: false } });
    await vi.advanceTimersByTimeAsync(4100);
    expect(read).toHaveBeenCalledTimes(3);
  });
  it('preserves save warnings for calls, presentations and trips', () => {
    for (const goal of ['call', 'presentation', 'trip'] as const) {
      const result = readiness(snapshot, goal, { busy: false, paused: false, capture: false, unsaved: false });
      expect(result.action).toContain('Save');
    }
  });
  it('hands migration to the copy picker only by choice without forwarding any folder grant', async () => {
    const transfer = vi.spyOn(store, 'openTool').mockImplementation(() => {});
    const panel = mount(FamilyGuide, { props: { snapshot, busy: false } });
    await panel.get('summary').trigger('click');
    expect(transfer).not.toHaveBeenCalled();
    expect(panel.text()).toContain('Last successful backup unknown');
    await panel.get('[data-testid=sc-family-transfer]').trigger('click');
    expect(transfer.mock.calls).toEqual([['copy-files']]);
    expect(read).not.toHaveBeenCalled();
  });
  it('copies a report only after preview and omits names, paths and unsupported readings', async () => {
    expect(helpReport({ ...snapshot, scratchFree: null }).lines).toContain('Free space unknown');
    const panel = mount(FamilyGuide, { props: { snapshot, busy: false } });
    expect(panel.text()).toContain('Save your work');
    expect(copy).not.toHaveBeenCalled();
    await panel.get('input').setValue(false);
    copy.mockResolvedValueOnce(true);
    await panel.get('button.primary').trigger('click');
    await flushPromises();
    expect(copy).toHaveBeenCalledOnce();
    const text = copy.mock.calls[0]?.[0];
    expect(text).toContain('There is work to save');
    expect(text).not.toMatch(/private|passport|tax-return/);
  });
});
