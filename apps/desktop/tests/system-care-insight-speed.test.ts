import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import SpeedChoice from '@/components/system-care/performance/SpeedChoice.vue';
import { notices, settings } from '@/lib/store';
import { timeline } from '@/lib/system-care/timeline';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));
enableAutoUnmount(afterEach);
afterEach(() => {
  read.mockReset();
  settings.resource = 'auto';
  notices.splice(0);
  timeline.value = [];
});

describe('Job speed in Safety Net', () => {
  it('records only confirmed speed changes and undo, never a failed save or preview', async () => {
    const panel = mount(SpeedChoice, { props: { enabled: true, waiting: null } });
    await panel.get('[data-testid=sc-performance-speed]').setValue('eco');
    expect(timeline.value).toEqual([]);
    read.mockRejectedValueOnce(new Error('save failed')).mockResolvedValue(null);
    const save = panel.get('[data-testid=sc-performance-apply]');
    await save.trigger('click');
    await flushPromises();
    expect(timeline.value).toEqual([]);
    await panel.get('[data-testid=sc-performance-speed]').setValue('eco');
    await save.trigger('click');
    await flushPromises();
    expect(timeline.value.map((event) => event.kind)).toEqual(['speed']);
    await panel.get('[data-testid=sc-performance-undo]').trigger('click');
    await flushPromises();
    expect(timeline.value.map((event) => event.kind)).toEqual(['speedUndo', 'speed']);
  });
});
