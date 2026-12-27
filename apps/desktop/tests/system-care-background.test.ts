import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CareMonitorStatus } from '@/bindings/CareMonitorStatus';
import BackgroundMonitor from '@/components/system-care/maintenance/BackgroundMonitor.vue';
import MaintenancePanel from '@/components/system-care/maintenance/MaintenancePanel.vue';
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
    expect(panel.get(field('latest')).text()).toContain('0 GiB free');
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
});
