import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import type { CareVitals } from '@/bindings/CareVitals';
import type { JobItem } from '@/bindings/JobItem';
import type { JobSnapshot } from '@/bindings/JobSnapshot';
import PerformancePanel from '@/components/system-care/performance/PerformancePanel.vue';
import { jobs, notices, settings } from '@/lib/store';
import type { SystemCareContext, SystemCareSnapshot } from '@/lib/system-care/contract';
import { firstWaiting, observe, readings, reviewQueue, type Timeline } from '@/lib/system-care/performance/model';
import { comparison, cpuPercent, finding, sampleInterval, sampleLimit, type Sample } from '@/lib/system-care/performance/monitor';

const read = vi.hoisted(() => vi.fn());
const forgetPreviews = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));
vi.mock('@/lib/tiles', async (real) => ({ ...(await real<typeof import('@/lib/tiles')>()), forgetAll: forgetPreviews }));

function context(visible = true): SystemCareContext {
  const snapshot: SystemCareSnapshot = {
    observedAt: 1700000000000,
    platform: 'macos',
    version: '1',
    scratchFree: null,
    scratchMissing: false,
    temporaryBytes: null,
    recoveryCount: null,
    captureCount: null,
    unsavedCount: 0,
    activeCount: 0,
    draftCount: 0,
    reservedMemoryMiB: 0,
    encoderSlots: 0,
    keepRecents: false,
    keepUnsaved: false,
    mailAutoStart: null,
    onBattery: null,
    freeMemoryMiB: null,
    cores: 4,
    folder: null,
  };
  return { tabId: 'test', visible, revision: 1, busy: false, error: '', snapshot, folder: null };
}

function item(state: JobItem['state'], patch: Partial<JobItem> = {}): JobItem {
  return {
    name: 'private-file.pdf',
    inputBytes: 120,
    state,
    phase: '',
    done: 0,
    total: null,
    outputs: [],
    error: null,
    ...patch,
  };
}

function set(id: string, ...items: JobItem[]) {
  const job: JobSnapshot = { job: id, items, state: items[0]!.state };
  jobs.set(id, job);
}

afterEach(() => {
  vi.useRealTimers();
  settings.resource = 'auto';
  notices.splice(0);
  jobs.clear();
  read.mockReset();
  forgetPreviews.mockReset();
});

function vitals(overrides: Partial<CareVitals> = {}): CareVitals {
  return {
    ...context().snapshot!,
    observedAt: Date.now(),
    running: 2,
    cpuTicks: null,
    taskLimit: 2,
    memoryLimitMiB: 4096,
    encoderLimit: 1,
    ...overrides,
  };
}

describe('Live performance checks', () => {
  it('releases idle previews only on request, once, without touching temporary results', async () => {
    let finish!: () => void;
    read.mockReturnValueOnce(
      new Promise<void>((done) => {
        finish = done;
      }),
    );
    const panel = mount(PerformancePanel, { props: { context: context() } });
    await panel.get('[data-testid="sc-task-previews"]').trigger('click');
    const button = panel.get('[data-testid="sc-performance-release"]');
    expect(panel.text()).toContain('Previews reload');
    expect(read).not.toHaveBeenCalled();
    await button.trigger('click');
    await button.trigger('click');
    expect(button.attributes('disabled')).toBeDefined();
    expect(read.mock.calls).toEqual([['releaseMemory']]);
    expect(forgetPreviews).not.toHaveBeenCalled();
    finish();
    await flushPromises();
    expect(forgetPreviews).toHaveBeenCalledOnce();
    expect(panel.text()).toContain('Idle previews released');
    expect(read.mock.calls).toEqual([['releaseMemory']]);
    panel.unmount();
  });

  it('keeps previews while hidden, while work is active or if the release fails', async () => {
    const panel = mount(PerformancePanel, { props: { context: context(false) } });
    await panel.get('[data-testid="sc-task-previews"]').trigger('click');
    const button = panel.get('[data-testid="sc-performance-release"]');
    await button.trigger('click');
    set('paused', item('paused'));
    await panel.setProps({ context: context() });
    await button.trigger('click');
    expect(read).not.toHaveBeenCalled();
    jobs.clear();
    await nextTick();
    read.mockRejectedValueOnce(new Error('/secret/job'));
    await button.trigger('click');
    await flushPromises();
    expect(read.mock.calls).toEqual([['releaseMemory']]);
    expect(forgetPreviews).not.toHaveBeenCalled();
    expect(panel.text()).toContain('Could not release previews');
    expect(panel.text()).not.toContain('/secret/job');
    panel.unmount();
  });

  it('uses only paired CPU ticks and reports missing, reset or impossible counters as unavailable', () => {
    expect(cpuPercent([40, 100], [65, 200])).toBe(25);
    expect(cpuPercent([40, 100], [40, 200])).toBe(0);
    expect(cpuPercent([40, 100], [60, 120])).toBe(100);
    expect(cpuPercent(null, [60, 120])).toBeNull();
    expect(cpuPercent([40, 100], null)).toBeNull();
    expect(cpuPercent([40, 100], [40, 100])).toBeNull();
    expect(cpuPercent([40, 100], [1, 200])).toBeNull();
    expect(cpuPercent([40, 100], [90, 110])).toBeNull();
    expect(cpuPercent([40, 100], [60, 2 ** 53])).toBeNull();
  });

  it('distinguishes sustained full worker slots, memory estimates and missing readings', () => {
    const readings = [1, 2, 3].map((n): Sample => ({
      vitals: vitals({ observedAt: n * sampleInterval }),
      waiting: 1,
      speed: 'balanced',
    }));
    expect(finding(readings.slice(0, 2))).toContain('Another reading');
    expect(finding(readings)).toContain('three readings');
    expect(comparison(readings[0]!, readings[1]!)).toContain('Memory change unavailable');
    const single = (patch: Partial<CareVitals>) =>
      finding([{ vitals: vitals({ running: 1, ...patch }), waiting: 1, speed: 'auto' }]);
    expect(single({ reservedMemoryMiB: 4096 })).toContain('memory budget');
    expect(single({ encoderSlots: 1 })).toContain('encoder slots');
    expect(single({ onBattery: true, platform: 'macos' })).toContain('Choose Quiet');
    expect(single({ onBattery: true, platform: 'windows' })).toContain('Automatic starts one file at a time on battery');
    expect(single({ onBattery: true, platform: 'linux' })).toContain('Automatic starts one file at a time on battery');
    expect(single({ scratchFree: 0 })).toContain('missing or full');
    expect(single({})).toContain('No clear queue');
  });

  it('only samples on request, marks a reading and stops at the limit without scanning folders', async () => {
    vi.useFakeTimers();
    read.mockImplementation(async () =>
      vitals({
        freeMemoryMiB: 2000 + read.mock.calls.length,
        cpuTicks: [read.mock.calls.length * 3, read.mock.calls.length * 10],
      }),
    );
    const panel = mount(PerformancePanel, {
      props: { context: { ...context(), folder: { name: 'example', grant: 'private' } } },
    });
    expect(read).not.toHaveBeenCalled();
    await panel.get('[data-testid="sc-performance-start"]').trigger('click');
    await vi.advanceTimersByTimeAsync(sampleInterval);
    expect(panel.get('[data-testid="sc-performance-cpu"]').text()).toBe('30%');
    await panel.get('[data-testid="sc-performance-mark"]').trigger('click');
    await vi.advanceTimersByTimeAsync(sampleInterval);
    expect(panel.text()).toContain('Marked reading 2 to latest');
    expect(panel.text()).toContain('+1 MiB');
    await vi.advanceTimersByTimeAsync(sampleInterval * sampleLimit);
    expect(read.mock.calls).toEqual(Array.from({ length: sampleLimit }, () => ['careVitals']));
    expect(panel.text()).toContain('Stopped');
    expect(panel.find('[data-testid="sc-performance-stop"]').exists()).toBe(false);
    panel.unmount();
  });

  it('stops sampling on Back and leaves the next check to the user', async () => {
    vi.useFakeTimers();
    read.mockImplementation(async () => vitals());
    const panel = mount(PerformancePanel, { props: { context: context() } });
    await panel.get('[data-testid="sc-performance-start"]').trigger('click');
    await vi.advanceTimersByTimeAsync(0);
    expect(read).toHaveBeenCalledOnce();
    await panel.get('[data-testid="sc-task-back"]').trigger('click');
    await vi.advanceTimersByTimeAsync(3 * sampleInterval);
    await panel.get('[data-testid="sc-task-activity"]').trigger('click');
    expect(panel.find('[data-testid="sc-performance-stop"]').exists()).toBe(false);
    expect(read).toHaveBeenCalledOnce();
    panel.unmount();
  });

  it('discards a late reply on hide and does not restart when shown again', async () => {
    vi.useFakeTimers();
    let finish!: (result: CareVitals) => void;
    read.mockReturnValueOnce(
      new Promise<CareVitals>((done) => {
        finish = done;
      }),
    );
    const panel = mount(PerformancePanel, { props: { context: context() } });
    await panel.get('[data-testid="sc-performance-start"]').trigger('click');
    await vi.advanceTimersByTimeAsync(sampleInterval * 2);
    expect(read).toHaveBeenCalledOnce();
    await panel.setProps({ context: context(false) });
    await panel.setProps({ context: context() });
    finish(vitals());
    await vi.advanceTimersByTimeAsync(60_000);
    expect(panel.find('[data-testid="sc-performance-reading"]').exists()).toBe(false);
    expect(read).toHaveBeenCalledOnce();
    panel.unmount();
  });

  it('previews, saves and restores a speed without disturbing a pause or superseding a later edit', async () => {
    set('paused', item('paused'));
    read.mockResolvedValue(null);
    const panel = mount(PerformancePanel, { props: { context: context() } });
    await panel.get('[data-testid="sc-task-speed"]').trigger('click');
    const select = panel.get('[data-testid="sc-performance-speed"]');
    const save = panel.get('[data-testid="sc-performance-apply"]');
    const undo = '[data-testid="sc-performance-undo"]';
    await select.setValue('eco');
    expect(panel.text()).toContain('Automatic → Quiet');
    expect(read).not.toHaveBeenCalled();
    await save.trigger('click');
    await flushPromises();
    expect(settings.resource).toBe('eco');
    expect(read).toHaveBeenCalledWith('setSettings', { settings: { ...settings, resource: 'eco' } });
    await panel.get(undo).trigger('click');
    await flushPromises();
    expect(settings.resource).toBe('auto');
    expect(panel.find(undo).exists()).toBe(false);
    await select.setValue('eco');
    await save.trigger('click');
    await flushPromises();
    settings.resource = 'fast';
    settings.resource = 'eco';
    await nextTick();
    expect(panel.find(undo).exists()).toBe(false);
    expect(jobs.get('paused')?.state).toBe('paused');
    expect(read).toHaveBeenCalledTimes(3);
    panel.unmount();
  });

  it('shows no success or undo after an unsuccessful save', async () => {
    vi.useFakeTimers();
    read.mockRejectedValueOnce(new Error('/private/error'));
    const panel = mount(PerformancePanel, { props: { context: context() } });
    await panel.get('[data-testid="sc-task-speed"]').trigger('click');
    await panel.get('[data-testid="sc-performance-speed"]').setValue('fast');
    await panel.get('[data-testid="sc-performance-apply"]').trigger('click');
    await vi.advanceTimersByTimeAsync(0);
    expect(settings.resource).toBe('auto');
    expect(panel.text()).toContain('could not be confirmed');
    expect(panel.find('[data-testid="sc-performance-undo"]').exists()).toBe(false);
    expect(panel.text()).not.toContain('/private/error');
    panel.unmount();
  });
});

describe('Computer Care performance', () => {
  it('separates five elapsed seconds from two overlapping workers reporting ten seconds', () => {
    set('J1', item('running'));
    set('J2', item('running'));
    const initial = reviewQueue(jobs);
    expect(initial.running).toBe(2);
    expect(initial.workerSeconds).toBeNull();
    const start = observe(null, initial.files[0]!, 100);
    const pace = { seconds: 5, rate: null, left: null };
    set('J1', item('completed', { pace }));
    set('J2', item('completed', { pace }));
    const end = reviewQueue(jobs);
    expect(observe(start, end.files[0]!, 5100).changes.at(-1)?.elapsed).toBe(5);
    expect(end.workerSeconds).toBe(10);
  });

  it('uses the first unpaused job even when it cannot yet start, without assuming which resource blocks it', async () => {
    set('small', item('queued'));
    set('video', item('queued'));
    set('waiting', item('paused'));
    set('held', item('paused', { held: true }));
    set('secret-id', item('running', { phase: 'encoding', done: 500, total: 1000 }));
    read.mockResolvedValue(['waiting', 'video', 'small']);
    const w = mount(PerformancePanel, { props: { context: context() } });
    await w.get('[data-testid="sc-task-activity"]').trigger('click');
    await flushPromises();
    expect(w.text()).toContain('Job 2 has the first unpaused file');
    expect(w.text()).toContain('must wait its turn');
    expect(w.text()).toContain('1 active · 2 paused');
    expect(w.text()).toContain('1 held worker');
    expect(w.html()).not.toMatch(/secret-id|private-file/);
    const select = w.get('select');
    await select.setValue('1');
    expect(w.text()).toContain('exact cause');
    await select.setValue('2');
    expect(w.text()).toContain('has not started');
    await select.setValue('3');
    expect(w.text()).toContain('keeps its estimated memory reservation');
    await select.setValue('4');
    expect(w.text()).toContain('Converting, 50%');
    expect(read.mock.calls).toEqual([['queueOrder']]);
    w.unmount();
  });

  it('does not guess at missing queue entries or read beyond its bounded list', () => {
    set('one', item('queued'));
    set('two', item('queued'));
    expect(firstWaiting(reviewQueue(jobs), ['one'])).toBeNull();
    expect(firstWaiting(reviewQueue(jobs), ['other', 'two', 'one'])).toBeNull();
    set('more', ...Array.from({ length: 300 }, () => item('queued')));
    const review = reviewQueue(jobs);
    expect(review.partial).toBe(true);
    expect(review.files).toHaveLength(256);
    expect(firstWaiting(review, ['one', 'two', 'more'])).toBeNull();
  });

  it('keeps distinct observations of startup, processing, checking, saving and interruption', async () => {
    set('one', item('queued'), item('queued'));
    read.mockResolvedValue(['one']);
    const w = mount(PerformancePanel, { props: { context: context() } });
    await w.get('[data-testid="sc-task-activity"]').trigger('click');
    await flushPromises();
    for (const step of [
      item('running'),
      item('running', { phase: 'encoding' }),
      item('verifying'),
      item('committing'),
      item('failed'),
    ]) {
      set('one', step, item('queued'));
      await nextTick();
    }
    const stages = w.get('ol').text();
    expect(stages).toMatch(/Waiting.*Worker started.*Processing.*Checking.*Saving.*Failed/);
    expect(read).toHaveBeenCalledOnce();
    set('one', item('queued'));
    await nextTick();
    expect(w.findAll('ol li')).toHaveLength(1);
    w.unmount();
  });

  it('keeps eight recent changes and separates jobs even if a process number is reused', () => {
    let history: Timeline | null = null;
    const pid = 7;
    for (let i = 0; i < 10; i++) {
      const current = { ...item(i % 2 ? 'verifying' : 'running'), pid };
      set('A', current);
      history = observe(history, reviewQueue(jobs).files[0]!, i);
    }
    expect(history?.changes).toHaveLength(8);
    jobs.delete('A');
    const next = { ...item('running'), pid };
    set('B', next);
    const queue = reviewQueue(jobs);
    expect(queue.files[0]).not.toHaveProperty('pid');
    expect(observe(history, queue.files[0]!, 11).changes).toEqual([{ phase: 'Worker started', elapsed: 0 }]);
    expect(queue.workerSeconds).toBeNull();
  });

  it('drops late replies when hidden and leaves a user pause and speed choice alone', async () => {
    const speed = settings.resource;
    set('A', item('queued'));
    set('B', item('queued'));
    const w = mount(PerformancePanel, { props: { context: context(false) } });
    await w.get('[data-testid="sc-task-activity"]').trigger('click');
    expect(read).not.toHaveBeenCalled();
    let finish!: (order: string[]) => void;
    read.mockReturnValueOnce(
      new Promise<string[]>((done) => {
        finish = done;
      }),
    );
    await w.setProps({ context: context() });
    await w.setProps({ context: context(false) });
    set('A', item('paused'));
    read.mockResolvedValueOnce(['A', 'B']);
    await w.setProps({ context: { ...context(), revision: 2 } });
    await flushPromises();
    finish(['A']);
    await flushPromises();
    expect(w.text()).toContain('Job 2 is first');
    expect(jobs.get('A')?.items[0]?.state).toBe('paused');
    expect(settings.resource).toBe(speed);
    expect(read.mock.calls).toEqual([['queueOrder'], ['queueOrder']]);
    w.unmount();
  });

  it('resets the selected timeline and ignores an earlier review even when the panel stays visible', async () => {
    set('A', item('queued'));
    set('B', item('queued'));
    let finish!: (order: string[]) => void;
    read
      .mockReturnValueOnce(
        new Promise<string[]>((done) => {
          finish = done;
        }),
      )
      .mockResolvedValueOnce(['B', 'A']);
    const w = mount(PerformancePanel, { props: { context: context() } });
    await w.get('[data-testid="sc-task-activity"]').trigger('click');
    set('A', item('running', { phase: 'encoding' }));
    await nextTick();
    expect(w.findAll('ol li')).toHaveLength(2);
    set('A', item('queued'));
    await w.setProps({ context: { ...context(), revision: 2 } });
    await flushPromises();
    finish(['A', 'B']);
    await flushPromises();
    expect(w.findAll('ol li')).toHaveLength(1);
    expect(w.text()).toContain('Job 2 is first');
    expect(read).toHaveBeenCalledTimes(2);
    w.unmount();
  });

  it('treats a failed order request as partial and retries without showing private details', async () => {
    set('A', item('queued'));
    read.mockRejectedValueOnce(new Error('/private/sensitive-example')).mockResolvedValueOnce(['A']);
    const w = mount(PerformancePanel, { props: { context: context() } });
    await w.get('[data-testid="sc-task-activity"]').trigger('click');
    await flushPromises();
    expect(w.text()).toContain('Queue order unavailable');
    expect(w.text()).not.toContain('sensitive-example');
    await w.get('[data-testid="sc-performance-order"]').trigger('click');
    await flushPromises();
    expect(w.text()).toContain('Job 1 is first');
    w.unmount();
  });

  it('distinguishes an unsupported sensor, unavailable data and a measured zero', async () => {
    const initial = context();
    const snapshot = initial.snapshot!;
    const w = mount(PerformancePanel, { props: { context: initial } });
    await w.get('[data-testid="sc-task-activity"]').trigger('click');
    expect(w.text()).toContain('No job details');
    expect(w.text()).toContain('Unavailable');
    expect(w.text()).toContain('Available memory (est.)');
    expect(w.text()).toContain('installed memory, even on battery');
    expect(readings({ ...snapshot, platform: 'unknown' })[0]?.value).toBe('Unsupported');
    expect(readings({ ...snapshot, onBattery: true, freeMemoryMiB: 512 })).toContainEqual({
      label: 'Available memory (est.)',
      value: '512 MiB',
    });
    expect(readings({ ...snapshot, platform: 'linux' })[0]?.value).toBe('Unavailable');
    await w.setProps({
      context: {
        ...initial,
        snapshot: {
          ...snapshot,
          platform: 'windows',
          freeMemoryMiB: 0,
          onBattery: false,
          reservedMemoryMiB: 256,
          encoderSlots: 1,
        },
      },
    });
    expect(w.text()).toContain('0 MiB');
    expect(w.text()).toContain('External power');
    expect(w.text()).toContain('256 MiB');
    expect(readings({ ...snapshot, encoderSlots: 1 })).toContainEqual({ label: 'Encoder slots reserved', value: '1' });
    expect(w.text()).toContain('finishes before the pause');
    await w.get('[data-testid="sc-performance-storage"]').trigger('click');
    expect(w.emitted('request')).toEqual([[{ type: 'navigate', section: 'storage' }]]);
    expect(read).not.toHaveBeenCalled();
    w.unmount();
  });
});

describe('Review changes to the current job', () => {
  it('discards a pending pause when the selection changes and confirms only the requested job', async () => {
    set('alpha', item('running'));
    set('beta', item('running'));
    const panel = mount(PerformancePanel, { props: { context: context() } });
    await panel.get('[data-testid=sc-task-activity]').trigger('click');
    const review = () => panel.get('[data-testid=sc-job-review]').trigger('click');
    const confirm = '[data-testid=sc-job-confirm]';
    await review();
    expect(panel.get(confirm).text()).toBe('Pause job');
    await panel.get('[data-testid=sc-performance-file]').setValue('1');
    expect(panel.find(confirm).exists()).toBe(false);
    expect(read).not.toHaveBeenCalled();
    await review();
    await panel.get(confirm).trigger('click');
    await flushPromises();
    expect(read.mock.calls).toEqual([['pause', { job: 'beta', on: true }]]);
    set('beta', item('paused'));
    await nextTick();
    await review();
    expect(panel.get(confirm).text()).toBe('Resume job');
    await panel.get(confirm).trigger('click');
    await flushPromises();
    expect(read.mock.calls.at(-1)).toEqual(['pause', { job: 'beta', on: false }]);
    expect(panel.html()).not.toContain('private-file');
    panel.unmount();
  });
});
