import { settings as accessSettings } from '@/lib/store';
import { beforeEach as prepareMap } from 'vitest';
import { mount, flushPromises } from '@vue/test-utils';
import { afterEach, it, expect, vi } from 'vitest';
import { active, activeId, tabs } from '@/lib/store';
import StoragePanel from '@/components/system-care/storage/StoragePanel.vue';
import type { CareFolder } from '@/bindings/CareFolder';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { compareListings } from '@/lib/system-care/storage/archive';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));

const row = { name: 'Photo', logical: 30, directory: false, files: 1, skipped: 0, allocated: null };
const work: CareFolder = {
  rows: [row, { ...row, name: 'A' }],
  logical: 60,
  files: 2,
  free: 300,
  directories: 0,
  skipped: 0,
  linked: 0,
  truncated: false,
  allocated: null,
  samePool: null,
};
const archive = { ...work, rows: [row, { ...row, name: 'B' }] };
const context: SystemCareContext = {
  visible: true,
  tabId: 'archive',
  revision: 1,
  recursive: true,
  busy: false,
  error: '',
  folder: { name: 'Working', grant: 'private-scope' },
  snapshot: {
    observedAt: 100,
    folder: work,
    platform: 'linux',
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
  },
};
const grant = { folder: true, grant: 'private-archive', name: 'Backup' };
afterEach(() => {
  tabs.splice(1);
  activeId.value = 'home';
  read.mockReset();
});

it('declines ambiguous or incomplete comparisons and separates a file from a same-size folder', () => {
  for (const bad of [
    { ...archive, skipped: 1 },
    { ...archive, truncated: true },
    { ...archive, linked: 1 },
    { ...archive, rows: [row, row] },
  ]) {
    expect(compareListings(work, bad)).toBeNull();
  }
  expect(compareListings(work, { ...archive, rows: [{ ...row, directory: true }] })?.counts.different).toBe(1);
});

it('checks archive listings with a separate read-only grant and opens content comparison without carrying either grant', async () => {
  const panel = mount(StoragePanel, { props: { context } });
  await panel.get('[data-testid=sc-space-tools]').trigger('click');
  await panel.get('[data-testid=sc-task-archive]').trigger('click');
  expect(read).not.toHaveBeenCalled();
  read.mockResolvedValue(undefined).mockResolvedValueOnce(grant).mockResolvedValueOnce({ folder: archive, observedAt: 101 });
  await panel.get('[data-testid=sc-archive-folder]').trigger('click');
  await flushPromises();
  expect(read.mock.calls.map(([cmd]) => cmd)).toEqual(['pickCareFolder', 'systemCare', 'forgetCareFolder']);
  expect(read).toHaveBeenNthCalledWith(2, 'systemCare', { id: expect.any(String), grant: grant.grant, recursive: true });
  expect(read).toHaveBeenLastCalledWith('forgetCareFolder', { grant: grant.grant });
  const view = panel.get('[data-testid=sc-archive-review]');
  expect(view.html()).not.toContain('private-');
  expect(view.findAll('tbody tr')).toHaveLength(3);
  expect(view.text()).toContain('Equal sizes can hide different contents');
  await view.get('.filters button').trigger('click');
  expect(view.findAll('tbody tr')).toHaveLength(1);
  expect(view.get('tbody').text()).toContain('Working list only');
  await panel.get('[data-testid=sc-open-folder-comparison]').trigger('click');
  expect(active.value).toMatchObject({ tool: 'files', files: [], values: { section: 'compare-folders' } });
  expect(JSON.stringify(active.value)).not.toContain('private-');
  expect(read).toHaveBeenCalledTimes(3);
  panel.unmount();
});

it('forgets a late archive picker result without ever scanning a hidden folder', async () => {
  let finish!: (value: typeof grant) => void;
  read.mockResolvedValue(undefined).mockReturnValueOnce(
    new Promise((resolve) => {
      finish = resolve;
    }),
  );
  const panel = mount(StoragePanel, { props: { context } });
  await panel.get('[data-testid=sc-space-tools]').trigger('click');
  await panel.get('[data-testid=sc-task-archive]').trigger('click');
  await panel.get('[data-testid=sc-archive-folder]').trigger('click');
  await panel.setProps({ context: { ...context, visible: false } });
  finish(grant);
  await flushPromises();
  expect(read.mock.calls.map(([cmd]) => cmd)).toEqual(['pickCareFolder', 'forgetCareFolder']);
  expect(panel.text()).not.toContain('Backup');
  panel.unmount();
});

prepareMap(() => {
  accessSettings.careFolderChoice = false;
});
