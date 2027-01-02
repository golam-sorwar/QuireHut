import { rail } from '@/lib/system-care/scenes';
import { reviewSelection, type TemporaryItem } from '@/lib/system-care/cleanup/model';
import { reviewInstallations, type Installation } from '@/lib/system-care/apps/model';
import { retentionSummary } from '@/lib/system-care/privacy/model';
import { assessCapacity, previewReview, type PeakDemand } from '@/lib/system-care/maintenance/model';
import { reviewQueue } from '@/lib/system-care/performance/model';
import { record } from '@/lib/system-care/storage/model';
import type { JobItem } from '@/bindings/JobItem';
import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { computed, nextTick, ref } from 'vue';
import { directAction, shelfOf } from '@/lib/navigate';
import { findAnything, searchTools } from '@/lib/search';
import { tabVisible } from '@/lib/shortcuts';
import { activeId, openSearched, openTool, settings, tabs } from '@/lib/store';
import { type SystemCareSnapshot } from '@/lib/system-care/contract';
import { tools } from '@/lib/tools';
import SystemCareView from '@/views/SystemCareView.vue';

const bridge = vi.hoisted(() => ({
  systemCare: vi.fn(),
  careSpace: vi.fn(),
  careFolders: vi.fn(),
  careCaches: vi.fn(),
  careAccess: vi.fn(),
  pickCareFolder: vi.fn(),
  forgetCareFolder: vi.fn(),
  cancelSystemCare: vi.fn(),
}));

vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: async (name: keyof typeof bridge, args: unknown) => bridge[name]?.(args) ?? null,
}));

function snapshot(): SystemCareSnapshot {
  return {
    observedAt: 1700000000000,
    platform: 'linux',
    version: '1',
    scratchFree: 14000000,
    scratchMissing: false,
    temporaryBytes: 12000,
    recoveryCount: 0,
    captureCount: 0,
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
    folder: null,
  };
}

function open(shown = ref(true)) {
  return mount(SystemCareView, {
    props: { id: 'review' },
    global: { provide: { [tabVisible]: computed(() => shown.value) } },
  });
}

beforeEach(() => {
  vi.resetAllMocks();
  bridge.systemCare.mockImplementation(snapshot);
});
afterEach(() => {
  tabs.splice(1);
  activeId.value = 'home';
});

describe('Computer Care workspace', () => {
  it('uses one file-independent tool and reuses its open tab for all six sections', () => {
    const matches = tools.filter((t) => t.id === 'system-care');
    expect(matches).toEqual([expect.objectContaining({ name: 'Computer Care', view: 'page', kinds: [] })]);
    expect(shelfOf('system-care', 'Automate')).toBe('Studios');
    openTool('system-care');
    const id = activeId.value;
    for (const title of ['system care', 'Computer Care']) {
      expect(searchTools(title)[0]?.id).toBe('system-care');
      expect(findAnything(title).rows[0]?.key).toBe('system-care');
      expect(directAction(title + ' privacy')).toEqual({ tool: 'system-care', values: { section: 'privacy' } });
      openSearched(title, 'system-care');
      expect(activeId.value).toBe(id);
    }
    for (const [phrase, section] of [
      ['System Cleanup', 'cleanup'],
      ['disk space', 'storage'],
      ['Apps & Startup', 'apps'],
      ['browser privacy', 'privacy'],
      ['Performance', 'performance'],
      ['Maintenance', 'maintenance'],
    ]) {
      expect(searchTools(phrase!)[0]?.id).toBe('system-care');
      expect(findAnything(phrase!).rows[0]?.key).toBe('system-care');
      expect(directAction(phrase!)).toEqual({ tool: 'system-care', values: { section } });
      openSearched(phrase!, 'system-care');
      expect(activeId.value).toBe(id);
      expect(tabs.at(-1)).toMatchObject({ id, files: [], values: { section } });
    }
    expect(tabs.filter((tab) => tab.kind === 'tool' && tab.tool === 'system-care')).toHaveLength(1);
    expect(searchTools('remove hidden data')[0]?.id).toBe('sanitise');
    expect(directAction('clean up PDF')).toBeNull();
  });

  it('connects each real panel, supports keyboard navigation and shares one snapshot', async () => {
    const w = open();
    expect(w.get('[role="tab"][aria-selected="true"]').text()).toBe('Overview');
    for (const section of rail) {
      const current = w.get('[role="tab"][aria-selected="true"]');
      expect(current.attributes('aria-controls')).toBe('review-panel-' + section);
      await vi.waitFor(() => expect(w.get('#review-panel-' + section).isVisible()).toBe(true), { timeout: 4000 });
      await current.trigger('keydown', { key: 'ArrowRight' });
    }
    expect(w.get('[role="tab"][aria-selected="true"]').text()).toBe('Overview');
    await w.setProps({ section: 'storage', routeSerial: 1 });
    expect(w.get('[role="tab"][aria-selected="true"]').text()).toBe('Space');
    await w.get('[role="tab"][aria-selected="true"]').trigger('keydown', { key: 'End' });
    expect(w.get('[role="tab"][aria-selected="true"]').text()).toBe('Recovery');
    await w.setProps({ section: 'storage', routeSerial: 2 });
    expect(w.get('[role="tab"][aria-selected="true"]').text()).toBe('Space');
    expect(bridge.systemCare).toHaveBeenCalledTimes(1);
    expect(bridge.systemCare).toHaveBeenCalledWith({ id: 'review-1', grant: undefined, recursive: false });
    w.unmount();
  });

  it.each(['linux', 'windows', 'macos'])('opens the relevant permission choice without granting it on %s', async (platform) => {
    bridge.systemCare.mockReturnValue({ ...snapshot(), platform });
    const plan = (name: string, status = 'Permission needed') => ({
      plan: name,
      items: [],
      sources: [{ name, status, count: 0 }],
      limited: false,
      skipped: 0,
    });
    bridge.careFolders.mockReturnValue(plan('Projects and installers'));
    bridge.careCaches.mockImplementation(({ browser }) =>
      browser && platform === 'macos' ? plan('Browser profiles') : plan('Cache', 'Not allowed'),
    );
    const w = open();
    await flushPromises();
    await w.get('[data-testid=sc-start-check]').trigger('click');
    await flushPromises();
    await w.get('[data-testid=sc-review-groups]').trigger('click');
    const choices = w.findAll('[data-state=access] button');
    expect(choices.map((button) => button.text())).toEqual(
      platform === 'macos' ? ['Review folder access', 'Review protected app data'] : ['Review folder access'],
    );
    await choices.at(-1)!.trigger('click');
    if (platform === 'macos') {
      await vi.waitFor(() => expect(w.find('[data-testid=sc-permission-protected]').exists()).toBe(true), { timeout: 4000 });
      expect(w.get('[data-testid=sc-permission-protected]').attributes('aria-pressed')).toBe('true');
    } else expect(w.get('[data-testid=sc-home-choice]').element).toHaveProperty('checked', false);
    expect(bridge.careAccess).not.toHaveBeenCalled();
    expect(settings.careFolderChoice).not.toBe(true);
    expect(settings.careProtectedChoice).not.toBe(true);
    w.unmount();
  });

  it('measures home drive space again on a full check but not a group retry', async () => {
    const reading = { rows: [], capacity: 100e9, free: 20e9 };
    bridge.careSpace.mockReturnValueOnce(reading).mockReturnValue({ ...reading, free: 2e9 });
    const w = open();
    await flushPromises();
    await w.get('[data-testid=sc-start-check]').trigger('click');
    await flushPromises();
    expect(w.get('[data-testid=sc-check-storage]').text()).toContain('20 GB free');
    await w
      .findAll('button')
      .find((b) => b.text() === 'Check again')!
      .trigger('click');
    await flushPromises();
    expect(w.get('[data-testid=sc-check-storage]').text()).toContain('2 GB free');
    expect(w.get('[data-testid=sc-results] h2').text()).toBe('Low on space');
    await w.get('[data-testid=sc-refresh]').trigger('click');
    await flushPromises();
    expect(bridge.careSpace).toHaveBeenCalledTimes(3);
    await w.get('[data-testid=sc-review-groups]').trigger('click');
    await w.get('[data-testid=sc-retry-folders]').trigger('click');
    await flushPromises();
    expect(bridge.careSpace).toHaveBeenCalledTimes(3);
    w.unmount();
  });

  it('does not start another check when a cancelled refresh answers late', async () => {
    const w = open();
    await flushPromises();
    await w.get('[data-testid=sc-start-check]').trigger('click');
    await flushPromises();
    await w.get('[data-testid=sc-detailed]').trigger('click');
    let finish!: (value: SystemCareSnapshot) => void;
    bridge.systemCare.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
    await w.get('[data-testid=sc-refresh]').trigger('click');
    await w.get('[data-testid=sc-cancel]').trigger('click');
    finish(snapshot());
    await flushPromises();
    expect(bridge.careCaches).toHaveBeenCalledTimes(2);
    expect(bridge.careSpace).toHaveBeenCalledTimes(1);
    w.unmount();
  });

  it('retries only the requested group when the drive map is missing', async () => {
    const w = open();
    await flushPromises();
    await w.get('[data-testid=sc-start-check]').trigger('click');
    await flushPromises();
    expect(bridge.careSpace).toHaveBeenCalledTimes(1);
    await w.get('[data-testid=sc-review-groups]').trigger('click');
    await w.get('[data-testid=sc-retry-folders]').trigger('click');
    await flushPromises();
    expect(bridge.careFolders).toHaveBeenCalledTimes(2);
    expect(bridge.careCaches).toHaveBeenCalledTimes(2);
    expect(bridge.careSpace).toHaveBeenCalledTimes(1);
    w.unmount();
  });

  it('finishes a reading in a hidden tab and never starts one there', async () => {
    const shown = ref(false);
    let resolve!: (value: SystemCareSnapshot) => void;
    bridge.systemCare.mockReturnValueOnce(
      new Promise<SystemCareSnapshot>((done) => {
        resolve = done;
      }),
    );
    const w = open(shown);
    expect(bridge.systemCare).not.toHaveBeenCalled();
    shown.value = true;
    await nextTick();
    shown.value = false;
    resolve(snapshot());
    await flushPromises();
    expect(bridge.cancelSystemCare).not.toHaveBeenCalled();
    shown.value = true;
    await nextTick();
    expect(bridge.systemCare).toHaveBeenCalledTimes(1);
    expect(w.get('header').text()).toContain('Linux');
    w.unmount();
  });

  it('leaves an open tool as it is when another tab was in front', async () => {
    const shown = ref(true);
    const w = open(shown);
    await flushPromises();
    await w.setProps({ section: 'cleanup', routeSerial: 1 });
    await w.get('[data-testid=sc-all-tools]').trigger('click');
    await vi.waitFor(() => expect(w.find('[data-testid=sc-task-protected]').exists()).toBe(true), { timeout: 4000 });
    await w.get('[data-testid=sc-task-protected]').trigger('click');
    await flushPromises();
    const tool = () => w.find('[data-testid=sc-task-back]').exists();
    expect(tool()).toBe(true);
    shown.value = false;
    await flushPromises();
    shown.value = true;
    await flushPromises();
    expect(tool()).toBe(true);
    w.unmount();
  });

  it('releases folder access on replacement, clear and disposal, keeping identifiers private', async () => {
    const w = open();
    await flushPromises();
    await w.get('[data-testid="sc-detailed"]').trigger('click');
    for (const grant of ['first-secret', 'second-secret', 'third-secret']) {
      bridge.pickCareFolder.mockResolvedValueOnce({ grant, name: 'Test folder', folder: true });
      await w.get('[data-testid="sc-choose-folder"]').trigger('click');
      await flushPromises();
      expect(bridge.systemCare).toHaveBeenLastCalledWith(expect.objectContaining({ grant }));
      expect(w.text()).not.toContain(grant);
      expect(w.get('[role="alert"]').text()).toContain('Folder details are unavailable');
      if (grant === 'second-secret') {
        await w.get('[data-testid="sc-clear-folder"]').trigger('click');
        await flushPromises();
        expect(bridge.systemCare).toHaveBeenLastCalledWith(expect.objectContaining({ grant: undefined }));
      }
    }
    w.unmount();
    expect(bridge.forgetCareFolder.mock.calls).toEqual([
      [{ grant: 'first-secret' }],
      [{ grant: 'second-secret' }],
      [{ grant: 'third-secret' }],
    ]);
  });

  it('returns a grant arriving after close without starting a scan', async () => {
    let finish!: (value: unknown) => void;
    bridge.pickCareFolder.mockReturnValueOnce(
      new Promise((done) => {
        finish = done;
      }),
    );
    const w = open();
    await flushPromises();
    await w.get('[data-testid="sc-detailed"]').trigger('click');
    await w.get('[data-testid="sc-choose-folder"]').trigger('click');
    w.unmount();
    finish({ grant: 'late', name: 'Test folder', folder: true });
    await flushPromises();
    expect(bridge.forgetCareFolder).toHaveBeenCalledWith({ grant: 'late' });
    expect(bridge.systemCare).toHaveBeenCalledTimes(1);
  });

  it('hides native error details and lets people retry', async () => {
    bridge.systemCare.mockRejectedValueOnce(new Error('/private/sensitive-example'));
    const w = open();
    await flushPromises();
    expect(w.get('[role="alert"]').text()).toContain('Refresh');
    expect(w.text()).not.toContain('sensitive-example');
    await w.get('[data-testid="sc-refresh"]').trigger('click');
    await flushPromises();
    expect(w.find('[role="alert"]').exists()).toBe(false);
    expect(w.get('header').text()).toContain('Linux');
    w.unmount();
  });
});

it('counts one peak across the six sections and credits space only after a new observation', () => {
  const GiB = 2 ** 30;
  const now = 1700000000000;
  const reading = (space: number, when = now): SystemCareSnapshot => ({
    ...snapshot(),
    observedAt: when,
    scratchFree: space * GiB,
    folder: {
      samePool: true,
      free: space * GiB,
      logical: 3 * GiB,
      allocated: null,
      truncated: false,
      skipped: 0,
      files: 1,
      directories: 0,
      linked: 0,
      rows: [{ name: 'Personal name', directory: false, logical: 3 * GiB, allocated: null, files: 1, skipped: 0 }],
    },
  });
  const first = reading(12);
  const measured = record([], now, first.folder!);
  expect(measured[0]?.free).toBe(12 * GiB);
  expect(JSON.stringify(retentionSummary(first))).not.toContain('Personal name');
  const app: Installation = {
    ref: 'a',
    name: 'Example',
    version: '1',
    source: 'store',
    scope: 'account',
    state: 'installed',
    helpers: [{ ref: 'shared', link: 'required' }],
    launches: [],
  };
  expect(reviewInstallations([app, { ...app, version: '2' }])[0]?.helpers?.[0]?.blocker).toBe('shared');
  const item: JobItem = {
    name: 'Personal name',
    state: 'running',
    phase: 'render',
    done: 0,
    total: null,
    inputBytes: 1,
    outputs: [],
    error: null,
  };
  const jobs = reviewQueue(new Map(['a', 'b'].map((job) => [job, { job, items: [item], state: 'running' as const }])));
  expect(jobs.running).toBe(2);
  const current = { session: 'S', object: 'F1', parent: 'P' };
  const render: TemporaryItem = {
    current,
    receipt: current,
    scope: 'scratch',
    finished: true,
    verifiedResult: true,
    dependencies: [],
    sourceSets: [['source']],
    rebuild: { bytes: 2 * GiB, start: 0, end: 1 },
  };
  const capture = { ...current, object: 'F2' };
  const selected = reviewSelection(
    [render, render, { ...render, current: capture, receipt: capture, dependencies: ['capture'] }],
    'S',
  );
  expect([...selected.storage.keys()]).toEqual(['F1']);
  const demand: PeakDemand[] = [
    { id: 'a', pool: 'output', bytes: 9 * GiB, start: 0, end: 1 },
    { id: 'b', pool: 'temporary', bytes: 5 * GiB, start: 0, end: 1 },
  ];
  expect(assessCapacity(first, demand, now).shortfall).toBe(2 * GiB);
  const after = reading(15, now + 1);
  const rebuild = selected.storage.get('F1')!;
  expect(assessCapacity(after, [...demand, { id: 'F1', pool: 'temporary', ...rebuild }], now + 1).shortfall).toBe(GiB);
  expect(previewReview({ now, triggers: [{ kind: 'weekly', at: now }], recording: true }).state).toBe('deferred');
});
