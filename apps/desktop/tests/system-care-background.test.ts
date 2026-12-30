import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CareMonitorStatus } from '@/bindings/CareMonitorStatus';
import BackgroundMonitor from '@/components/system-care/maintenance/BackgroundMonitor.vue';
import MaintenancePanel from '@/components/system-care/maintenance/MaintenancePanel.vue';
import { grown } from '@/lib/system-care/maintenance/growth';
import { settings } from '@/lib/store';
import { acceptMonitor, background, loadMonitor } from '@/lib/system-care/maintenance/background';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));

function state(revision = 1, running = false): CareMonitorStatus {
  return {
    revision,
    running,
    error: false,
    lowSpace: false,
    highCpu: false,
    history: [],
    settings: {
      enabled: running,
      intervalMinutes: 5,
      minimumGiB: 2,
      cpuPercent: 90,
      mainsOnly: false,
      quiet: false,
    },
  };
}

const field = (s: string) => '[data-testid="sc-background-' + s + '"]';
enableAutoUnmount(afterEach);
beforeEach(() => {
  read.mockReset();
  background.value = null;
});
afterEach(() => {
  background.value = null;
});

describe('Computer Care background monitoring', () => {
  it('ignores a stale startup response and never starts a schedule just by visiting', async () => {
    read.mockResolvedValueOnce(state());
    const startup = loadMonitor();
    expect(acceptMonitor(state(2, true))).toBe(true);
    expect(await startup).toBe(true);
    expect(acceptMonitor(state(1))).toBe(false);
    const panel = mount(BackgroundMonitor, { props: { visible: true } });
    expect(panel.get(field('state')).text()).toBe('On');
    await panel.setProps({ visible: false });
    expect(background.value?.running).toBe(true);
    expect(read.mock.calls).toEqual([['careMonitor']]);
  });
  it('persists only confirmed thresholds, keeps checking while hidden and stops explicitly', async () => {
    acceptMonitor(state());
    const panel = mount(BackgroundMonitor, { props: { visible: true } });
    await panel.get(field('edit')).trigger('click');
    await panel.get(field('minimum')).setValue('0');
    expect(panel.get(field('enable')).attributes('disabled')).toBeDefined();
    await panel.get(field('minimum')).setValue('8');
    await panel.get(field('frequency')).setValue('1');
    await panel.get(field('cpu')).setValue(false);
    const running = state(2, true);
    Object.assign(running.settings, { minimumGiB: 8, intervalMinutes: 1, cpuPercent: 0 });
    read.mockResolvedValueOnce(running);
    await panel.get(field('enable')).trigger('click');
    await flushPromises();
    expect(read.mock.calls).toEqual([['careSetMonitor', { settings: running.settings }]]);
    await panel.setProps({ visible: false });
    acceptMonitor({ ...running, revision: 3, lowSpace: true, history: [{ at: 100, free: 0, cpu: null, reason: 'checked' }] });
    await panel.setProps({ visible: true });
    expect(panel.get(field('latest')).text()).toContain('Temporary drive 0 B free');
    expect(panel.get(field('warning')).text()).toContain('Low temporary space');
    read.mockResolvedValueOnce(state(4));
    await panel.get(field('stop')).trigger('click');
    await flushPromises();
    expect(read).toHaveBeenLastCalledWith('careSetMonitor', { settings: { ...running.settings, enabled: false } });
    expect(panel.find(field('latest')).exists()).toBe(false);
    expect(acceptMonitor({ ...running, revision: 3 })).toBe(false);
  });
  it('unmounts the local schedule when background checks take over', async () => {
    acceptMonitor(state());
    const panel = mount(MaintenancePanel, {
      props: { context: { tabId: 'test', revision: 1, visible: true, busy: false, error: '', snapshot: null, folder: null } },
    });
    const start = '[data-testid="sc-maintenance-start"]';
    expect(panel.find(start).exists()).toBe(true);
    acceptMonitor(state(2, true));
    await flushPromises();
    expect(panel.find(start).exists()).toBe(false);
    acceptMonitor(state(3));
    await flushPromises();
    expect(panel.find(start).exists()).toBe(true);
    expect(read).not.toHaveBeenCalled();
  });
  it('keeps failure details private and rechecks the broker before reporting the change', async () => {
    acceptMonitor(state(1, true));
    const panel = mount(BackgroundMonitor, { props: { visible: true } });
    read.mockRejectedValueOnce(new Error('/private/settings')).mockResolvedValueOnce(state(2, true));
    await panel.get(field('stop')).trigger('click');
    await flushPromises();
    expect(panel.get('[role="alert"]').text()).toContain('could not be confirmed');
    expect(panel.text()).not.toContain('/private/');
    expect(panel.get(field('state')).text()).toBe('On');
    expect(read).toHaveBeenLastCalledWith('careMonitor');
  });
  it('names a low home drive and tells what the weekly check waits for', async () => {
    const low = state(1, true);
    low.settings.weekly = true;
    acceptMonitor({ ...low, homeLowSpace: true, weeklyWait: 'power' });
    const panel = mount(BackgroundMonitor, { props: { visible: true } });
    expect(panel.get(field('warning')).text()).toContain('Low space on your home drive');
    expect(panel.get('[data-testid="sc-weekly-state"]').text()).toContain('waits for a charger');
    acceptMonitor({ ...low, revision: 2, lastWeeklyAt: 1_700_000_000_000 });
    await flushPromises();
    expect(panel.get('[data-testid="sc-weekly-state"]').text()).toContain('last on');
  });
  it('always shows the free space of the home drive and names it in the panel', async () => {
    const low = { ...state(1, true), homeLowSpace: true };
    const reading = { at: 100, free: 1e9, homeFree: 1e9, cpu: null, reason: 'checked' };
    low.settings = { ...low.settings, minimumGiB: 0, cpuPercent: 0, weekly: true };
    acceptMonitor({ ...low, history: [reading] });
    const panel = mount(BackgroundMonitor, { props: { visible: true } });
    expect(panel.get(field('latest')).text()).toMatch(/Home drive 1(\.0+)? GB free/);
    acceptMonitor({ ...low, revision: 2, weeklyWait: 'start', history: [{ ...reading, homeFree: undefined }] });
    await flushPromises();
    expect(panel.get(field('latest')).text()).toContain('Home drive unavailable');
    expect(panel.get(field('warning')).text()).toContain('Last confirmed earlier');
    expect(panel.get('[data-testid="sc-weekly-state"]').text()).toContain('the first few minutes');
    const whole = mount(MaintenancePanel, {
      props: { context: { tabId: 'test', revision: 1, visible: true, busy: false, error: '', snapshot: null, folder: null } },
    });
    expect(whole.text()).toContain('Low space on your home drive');
  });
  it('calls the time until the drive is full an estimate and first asks for enough readings', async () => {
    const forecast = '[data-testid="sc-drive-forecast"]';
    acceptMonitor({ ...state(1, true), forecast: { readings: 2 } });
    const panel = mount(BackgroundMonitor, { props: { visible: true } });
    expect(panel.get(forecast).text()).toContain('So far: 2.');
    acceptMonitor({ ...state(2, true), forecast: { readings: 4, dailyBytes: 1_000_000_000, days: 69 } });
    await flushPromises();
    expect(panel.get(forecast).text()).toMatch(/about 69 days\. This is an estimate/);
    acceptMonitor({ ...state(3, true), forecast: { readings: 4, dailyBytes: 0 } });
    await flushPromises();
    expect(panel.get(forecast).text()).toContain('not shrinking');
  });
  it('shows a reading that was asked for while the checks are off', () => {
    acceptMonitor({ ...state(1), history: [{ at: 100, free: 5e9, homeFree: 7e9, cpu: 12, reason: 'checked' }] });
    const panel = mount(BackgroundMonitor, { props: { visible: true } });
    expect(panel.get(field('state')).text()).toBe('Off');
    expect(panel.get(field('latest')).text()).toMatch(/Home drive 7.*free.*12% CPU/);
  });
  it('shows the space of each drive once and in GB', async () => {
    const reading = { at: 100, free: 42e9, homeFree: 42e9, oneDrive: true, cpu: null, reason: 'checked' };
    acceptMonitor({ ...state(1, true), history: [reading] });
    const panel = mount(BackgroundMonitor, { props: { visible: true } });
    const words = () => panel.get(field('latest')).text();
    expect(words().match(/free/g)).toHaveLength(1);
    expect(words()).toMatch(/Home drive 42(\.0+)? GB free/);
    expect(words()).not.toContain('GiB');
    acceptMonitor({ ...state(2, true), history: [{ ...reading, free: 7e9, oneDrive: undefined }] });
    await flushPromises();
    expect(words()).toMatch(/Temporary drive 7(\.0+)? GB free · Home drive 42(\.0+)? GB free/);
    expect(words()).not.toContain('GiB');
  });
  it('says what grew only from the same total of two complete checks a week apart', async () => {
    const day = 86_400_000;
    const row = (days: number, caches: number | null, browser: number | null = null) => ({
      at: days * day,
      caches,
      browser,
      held: null,
    });
    expect(grown([row(9, 3e9), row(1, 1e9)])).toEqual([{ label: 'App and developer caches', bytes: 2e9, since: day }]);
    expect(grown([row(9, null, 3e9), row(1, 1e9)])).toEqual([]);
    expect(grown([row(5, 3e9), row(1, 1e9)])).toEqual([]);
    expect(grown([row(9, 1e9), row(1, 3e9)])).toEqual([]);
    settings.careTotals = [row(9, 3e9), row(1, 1e9)];
    acceptMonitor(state(1, true));
    const panel = mount(BackgroundMonitor, { props: { visible: true } });
    expect(panel.get('[data-testid="sc-drive-forecast"]').text()).toContain('App and developer caches grew by');
    settings.careTotals = [];
  });
});
