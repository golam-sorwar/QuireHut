import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import DeviceOverview from '@/components/system-care/DeviceOverview.vue';
import SystemDetails from '@/components/system-care/SystemDetails.vue';
import type { SystemCareContext, SystemCareSnapshot } from '@/lib/system-care/contract';
import { freshness } from '@/lib/system-care/maintenance/model';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));

function context(): SystemCareContext {
  const snapshot: SystemCareSnapshot = {
    platform: 'linux',
    version: '1',
    observedAt: Date.now(),
    scratchFree: 50e9,
    scratchCapacity: 200e9,
    scratchMissing: false,
    temporaryBytes: 0,
    recoveryCount: 0,
    captureCount: 0,
    unsavedCount: 0,
    activeCount: 0,
    draftCount: 0,
    reservedMemoryMiB: 0,
    encoderSlots: 0,
    keepRecents: false,
    keepUnsaved: true,
    mailAutoStart: null,
    onBattery: null,
    freeMemoryMiB: null,
    cores: 4,
    folder: null,
  };
  return { tabId: 'dashboard', revision: 1, visible: true, busy: false, error: '', snapshot, folder: null };
}

const device = {
  batteryPercent: 37,
  cpuCelsius: 42,
  platform: 'linux',
  cpuModel: 'Example CPU',
  totalMemoryMiB: 8192,
  uptimeSeconds: 90000,
};
function sample(ticks: number[]) {
  return {
    cpuTicks: ticks,
    observedAt: Date.now(),
    platform: 'linux',
    freeMemoryMiB: 4096,
    scratchFree: 50e9,
    scratchMissing: false,
    onBattery: true,
  };
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] });
  let first = true;
  read.mockImplementation(async (name: string) => {
    if (name === 'careDevice') return device;
    if (name === 'careVitals') {
      const value = sample(first ? [1, 10] : [5, 20]);
      first = false;
      return value;
    }
    throw new Error('Unexpected request');
  });
});
afterEach(() => {
  vi.useRealTimers();
  read.mockReset();
});

describe('device overview', () => {
  it.each([
    { platform: 'linux', batteryCondition: 'Good', batteryCycles: 0, batteryCapacityPercent: 82, health: 'Good', cycles: '0' },
    {
      platform: 'macos',
      batteryCondition: 'Service Recommended',
      batteryCycles: 204,
      health: 'Service Recommended',
      cycles: '204',
    },
    { platform: 'windows', batteryCycles: 0, batteryCapacityPercent: 93, health: 'Not reported', cycles: 'Not reported' },
    { platform: 'linux', batteryCondition: '/private/sensor', batteryCycles: -1, health: 'Not reported', cycles: 'Not reported' },
  ])('shows only reported battery facts for $platform', async ({ health, cycles, ...fields }) => {
    read.mockResolvedValueOnce({ ...device, ...fields, batteryPresent: true });
    const dialog = mount(SystemDetails, { props: { snapshot: context().snapshot } });
    await dialog.get('[data-testid=sc-device]').trigger('click');
    await flushPromises();
    expect(dialog.get('[data-testid=sc-battery-health]').text()).toBe(health);
    expect(dialog.get('[data-testid=sc-battery-cycles]').text()).toBe(cycles);
    expect(dialog.text()).not.toContain('/private/');
    if ('batteryCapacityPercent' in fields && fields.batteryCapacityPercent)
      expect(dialog.text()).toContain(fields.batteryCapacityPercent + '% of design');
    dialog.unmount();
  });
  it('says that health is not available unless the system reports it', async () => {
    const health = '[data-testid="sc-health-summary"]';
    read.mockResolvedValueOnce({ ...device, cpuCelsius: undefined, batteryPresent: true, batteryCondition: '/private/sensor' });
    const unknown = mount(DeviceOverview, { props: { context: context() } });
    await flushPromises();
    expect(
      unknown
        .get(health)
        .text()
        .match(/Not available/g),
    ).toHaveLength(3);
    expect(unknown.text()).not.toContain('/private/');
    unknown.unmount();
    const facts = { batteryPresent: true, batteryCapacityPercent: 82, batteryCycles: 204, diskHealth: 'Verified' };
    read.mockResolvedValueOnce({ ...device, ...facts });
    const known = mount(DeviceOverview, { props: { context: context() } });
    await flushPromises();
    expect(known.get(health).text()).toMatch(/Verified.*82% capacity · 204 cycles.*42 °C/);
    known.unmount();
  });
  it('omits battery facts on a desktop even when a power source changes', async () => {
    read.mockResolvedValueOnce({ ...device, batteryPresent: false, batteryCycles: 100, batteryCondition: 'Good' });
    const dialog = mount(SystemDetails, { props: { snapshot: context().snapshot } });
    await dialog.get('[data-testid=sc-device]').trigger('click');
    await flushPromises();
    expect(dialog.text()).not.toContain('Battery');
    expect(dialog.text()).not.toContain('Charge cycles');
    dialog.unmount();
  });
  it('shares one reading with the dialog and never polls or scans', async () => {
    const props = context();
    const row = mount(DeviceOverview, { props: { context: props } });
    await flushPromises();
    expect(row.text()).toContain('Example CPU');
    expect(row.text()).toContain('Measuring…');
    const dialog = mount(SystemDetails, { props: { snapshot: props.snapshot } });
    await dialog.get('[data-testid="sc-device"]').trigger('click');
    await vi.advanceTimersByTimeAsync(1000);
    expect(row.text()).toContain('40%');
    expect(dialog.text()).toContain('40%');
    expect(row.text()).toContain('4 GiB');
    expect(row.text()).toContain('of 8 GiB');
    expect(row.text()).toContain('of 200 GB');
    expect(row.text()).toContain('1d 1h 0m');
    expect(row.text()).toContain('Battery');
    expect(row.text()).toContain('37%');
    await row.get('[data-testid="sc-overview-disk"]').trigger('click');
    expect(row.emitted('request')).toEqual([[{ type: 'navigate', section: 'storage' }]]);
    dialog.unmount();
    await row.setProps({ context: { ...props, visible: false } });
    await row.setProps({ context: props });
    expect(row.text()).toContain('40%');
    await vi.advanceTimersByTimeAsync(freshness);
    expect(row.find('[data-testid="sc-overview"]').exists()).toBe(false);
    expect(read.mock.calls).toEqual([['careDevice'], ['careVitals'], ['careVitals']]);
    row.unmount();
  });

  it('only reads a visible fresh review, cancels after hiding and accepts the next refresh', async () => {
    const props = context();
    const row = mount(DeviceOverview, { props: { context: { ...props, visible: false } } });
    const old = { ...props.snapshot!, observedAt: Date.now() - freshness };
    await row.setProps({ context: { ...props, snapshot: old } });
    expect(read).not.toHaveBeenCalled();
    await row.setProps({ context: props });
    await flushPromises();
    expect(read).toHaveBeenCalledTimes(2);
    await row.setProps({ context: { ...props, visible: false } });
    await vi.advanceTimersByTimeAsync(3000);
    expect(read).toHaveBeenCalledTimes(2);
    await row.setProps({ context: { ...context(), revision: 2 } });
    await flushPromises();
    await vi.advanceTimersByTimeAsync(1000);
    expect(read).toHaveBeenCalledTimes(5);
    expect(row.text()).not.toContain('40%');
    row.unmount();
  });

  it('restarts an interrupted CPU measurement when returning to the same snapshot', async () => {
    const props = context();
    read.mockResolvedValueOnce(device).mockResolvedValueOnce(sample([2, 10]));
    const row = mount(DeviceOverview, { props: { context: props } });
    await flushPromises();
    await row.setProps({ context: { ...props, visible: false } });
    await vi.advanceTimersByTimeAsync(1500);
    expect(read).toHaveBeenCalledTimes(2);
    await row.setProps({ context: props });
    await flushPromises();
    await vi.advanceTimersByTimeAsync(1000);
    expect(row.get('[data-testid="sc-overview-cpu"]').text()).toContain('40%');
    await vi.advanceTimersByTimeAsync(10000);
    expect(read).toHaveBeenCalledTimes(5);
    row.unmount();
  });

  it('handles partial device access, unknown counters and a missing temporary folder', async () => {
    const props = context();
    read.mockRejectedValueOnce(new Error('/private/device')).mockResolvedValueOnce({
      ...sample([1, 2]),
      cpuTicks: null,
      platform: 'macos',
      scratchMissing: true,
    });
    const row = mount(DeviceOverview, { props: { context: props } });
    await flushPromises();
    expect(row.text()).toContain('Est. available RAM');
    expect(row.text()).not.toContain('/private/');
    expect(row.get('[data-testid="sc-overview-cpu"]').text()).toContain('Unavailable');
    expect(row.get('[data-testid="sc-overview-disk"]').text()).toContain('Unavailable');
    expect(row.get('[data-testid="sc-overview-memory"]').text()).toContain('4 GiB');
    await vi.advanceTimersByTimeAsync(2000);
    expect(read).toHaveBeenCalledTimes(2);
    row.unmount();
  });

  it('ignores a late reply after a scope change', async () => {
    let finish!: (value: unknown) => void;
    read.mockReturnValueOnce(
      new Promise((resolve) => {
        finish = resolve;
      }),
    );
    const row = mount(DeviceOverview, { props: { context: context() } });
    await row.setProps({ context: { ...context(), revision: 2 } });
    await flushPromises();
    finish({ ...device, cpuModel: 'Expired' });
    await flushPromises();
    await vi.advanceTimersByTimeAsync(1500);
    expect(row.text()).toContain('Example CPU');
    expect(row.text()).not.toContain('Expired');
    expect(read).toHaveBeenCalledTimes(5);
    row.unmount();
  });
});
