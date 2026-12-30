import { computed, defineComponent, h } from 'vue';
import { flushPromises, mount } from '@vue/test-utils';
import { settings } from '@/lib/store';
import { beforeEach, afterEach, expect, it, vi } from 'vitest';
import type { CareFolder } from '@/bindings/CareFolder';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { asRow, coverage, mapAreas, unknownLabel } from '@/lib/system-care/storage/drive';
import { accountedTiles } from '@/lib/system-care/storage/analytics';
import { folderControls, useCareReview } from '@/lib/system-care/review';
import DriveMap from '@/components/system-care/storage/DriveMap.vue';
import ManagedStorage from '@/components/system-care/storage/ManagedStorage.vue';

const openTool = vi.hoisted(() => vi.fn());
vi.mock('@/lib/store', async (real) => ({ ...(await real<typeof import('@/lib/store')>()), openTool }));
const copyText = vi.hoisted(() => vi.fn());
vi.mock('@/lib/clipboard', () => ({ copyText }));
import TidyDownloads from '@/components/system-care/storage/TidyDownloads.vue';
import LargeFiles from '@/components/system-care/storage/LargeFiles.vue';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
beforeEach(() => {
  settings.careFolderChoice = false;
});
afterEach(() => {
  settings.careFolderChoice = undefined;
  vi.resetAllMocks();
});
const context: SystemCareContext = {
  tabId: 'drive',
  visible: true,
  revision: 1,
  folder: null,
  busy: false,
  error: '',
  snapshot: null,
};

function sample(identified = 70): CareFolder {
  const size = identified * 1e9;
  return {
    capacity: 120e9,
    free: 20e9,
    logical: 200e9,
    allocated: size,
    files: 1,
    directories: 1,
    linked: 0,
    skipped: 0,
    samePool: null,
    truncated: false,
    space: {
      cacheBytes: 0,
      identified: size,
      unknown: 100e9 - size,
      overlap: false,
      additional: 5e9,
      continuing: false,
      reasons: ['Phone backups'],
      volumes: [{ name: 'Backup disk', capacity: 200e9, free: 150e9 }],
      cloud: 2,
    },
    rows: [
      {
        ...asRow({ name: 'Movies', logical: 200e9, files: 1, allocated: size }),
        directory: true,
        largest: [{ name: 'Film.mov', logical: 200e9, allocated: size, files: 1 }],
      },
    ],
  };
}
it('opens only Windows Storage and warns before an old installation is removed', async () => {
  const reading = sample();
  const w = mount(ManagedStorage, { props: { rows: reading.rows, platform: 'windows', enabled: true } });
  expect(w.text()).not.toContain('go back');
  await w.setProps({ rows: [{ ...reading.rows[0]!, name: 'Previous Windows' }] });
  expect(w.text()).toContain('go back');
  expect(call).not.toHaveBeenCalled();
  call.mockRejectedValueOnce(new Error('unavailable'));
  await w.get('button').trigger('click');
  await flushPromises();
  expect(call).toHaveBeenCalledWith('careStorageSettings');
  expect(w.text()).toContain('Settings → System → Storage');
  await w.setProps({ platform: 'macos' });
  expect(w.find('button').exists()).toBe(false);
  w.unmount();
});

it('offers only fixed read-only checks for measured Linux areas and copies on request', async () => {
  const rows = ['System logs', 'Boot files', 'Snap packages', 'Flatpak runtimes', 'Package downloads', 'Other'].map((name) =>
    asRow({ name, logical: 1000, files: 1 }),
  );
  const w = mount(ManagedStorage, { props: { rows, platform: 'linux', enabled: true } });
  expect(w.findAll('code').map((c) => c.text())).toEqual([
    'uname -r',
    'journalctl --disk-usage',
    'snap list --all',
    'flatpak list --runtime',
    'du -sh /var/cache/apt/archives',
  ]);
  expect(copyText).not.toHaveBeenCalled();
  await w.get('[aria-label="Copy Journal size"]').trigger('click');
  expect(copyText).toHaveBeenCalledWith('journalctl --disk-usage');
  expect(call).not.toHaveBeenCalled();
  await w.setProps({ rows: [{ ...rows[0]!, files: 0 }] });
  expect(w.find('details').exists()).toBe(false);
  w.unmount();
});

function page() {
  return mount(
    defineComponent({
      setup() {
        useCareReview(
          'drive',
          computed(() => true),
        );
        return () => h(DriveMap, { context, tasks: [], active: true });
      },
    }),
  );
}

it('uses allocation rather than logical size and counts exactly the other 30 percent', () => {
  const reading = sample();
  expect(coverage(reading)).toEqual({ identified: 70e9, unknown: 30e9, enough: false, reliable: true, used: 100e9 });
  expect(accountedTiles(mapAreas(reading)).map((tile) => [tile.row?.name, tile.size])).toEqual([
    ['Movies', 70e9],
    [unknownLabel, 30e9],
  ]);
  expect(coverage(sample(79))?.enough).toBe(false);
  expect(coverage(sample(80))?.enough).toBe(true);
  expect(coverage({ ...reading, free: null })).toBeNull();
  expect(coverage(sample(101))).toMatchObject({ identified: 0, reliable: false, unknown: 100e9 });
});

it('preserves every measured byte and a selectable unknown block even for a tiny remainder', () => {
  for (const identified of [0, 1, 65, 99.999, 100]) {
    const reading = sample(identified);
    const each = reading.allocated! / 10;
    reading.rows = Array.from({ length: 10 }, (_, i) =>
      asRow({ name: 'Group ' + i, logical: 2 * each, allocated: each, files: 4 }),
    );
    const tiles = accountedTiles(mapAreas(reading));
    expect(tiles.reduce((sum, t) => sum + t.size, 0)).toEqual(100e9);
    expect(tiles.filter((t) => t.row?.name === unknownLabel)).toHaveLength(1);
    expect(tiles.find((t) => t.row?.name === unknownLabel)?.size).toBe(100e9 - reading.allocated!);
  }
});

it('shows only coverage until the second reading clears the headline threshold', async () => {
  let complete!: (r: CareFolder) => void;
  const quick = sample();
  quick.space!.continuing = true;
  call.mockImplementation(async (name: string) =>
    name === 'careSpace' ? quick : name === 'careSpaceDeep' ? new Promise((r) => (complete = r)) : null,
  );
  const w = page();
  await flushPromises();
  expect(w.get('h2').text()).toContain('Still measuring');
  expect(w.get('h2').text()).toContain('70 GB of 100 GB');
  expect(w.get('h2').text()).not.toContain('Movies');
  expect(w.get('[data-testid=sc-unidentified]').text()).toContain('30 GB');
  complete(sample(82));
  await flushPromises();
  expect(w.get('h2').text()).toContain('Movies · 82 GB');
  expect(w.text()).toContain('Backup disk');
  expect(w.text()).toContain('150 GB free');
  expect(w.text()).toContain('20 GB free');
  expect(w.text()).toContain('5 GB more');
  await w.get('[data-testid=sc-unidentified]').trigger('click');
  expect(w.text()).toContain('18 GB not identified');
  expect(w.text()).toContain('Phone backups');
  expect(w.text()).toContain('2 cloud entries');
  expect(call.mock.calls.map(([name]) => name)).toEqual(['systemCare', 'careSpace', 'careSpaceDeep']);
  w.unmount();
});

it('stops a deep read and ignores any late new headline', async () => {
  let complete!: (r: CareFolder) => void;
  const quick = sample();
  quick.space!.continuing = true;
  call.mockImplementation(async (name: string) =>
    name === 'careSpace' ? quick : name === 'careSpaceDeep' ? new Promise((r) => (complete = r)) : null,
  );
  const w = page();
  await flushPromises();
  await w
    .findAll('button')
    .find((b) => b.text() === 'Stop')!
    .trigger('click');
  expect(call).toHaveBeenLastCalledWith('cancelSystemCare', {
    id: call.mock.calls.find(([name]) => name === 'careSpaceDeep')![1].id,
  });
  complete(sample(83));
  await flushPromises();
  expect(w.get('h2').text()).toContain('70 GB of 100 GB');
  expect(w.get('h2').text()).not.toContain('Still measuring');
  w.unmount();
});

it('requires an explicit tick and fresh system choice, refusing an unrelated input', async () => {
  const w = mount(LargeFiles, {
    props: { context },
    global: { provide: { [folderControls as symbol]: { drive: sample(), libraries: true } } },
  });
  expect(w.findAll('input:checked')).toHaveLength(0);
  await w.get('input[aria-label="Select Film.mov"]').setValue(true);
  expect(w.emitted('selected')).toEqual([[70e9]]);
  expect(call).not.toHaveBeenCalled();
  call.mockResolvedValueOnce([{ name: 'Other.mov', bytes: 200e9, handle: 'private-other' }]).mockResolvedValue(null);
  const reveal = w.findAll('button').find((b) => b.text() === 'Show in folder')!;
  await reveal.trigger('click');
  await flushPromises();
  expect(call.mock.calls.map(([name]) => name)).toEqual(['pickFiles', 'forget']);
  expect(w.text()).toContain('same files');
  call.mockResolvedValueOnce([{ name: 'Film.mov', bytes: 200e9, handle: 'fresh' }]);
  await reveal.trigger('click');
  await flushPromises();
  expect(call).toHaveBeenCalledWith('revealFile', { handle: 'fresh' });
  expect(call).toHaveBeenLastCalledWith('forget', { handles: ['fresh'] });
  w.unmount();
});

it('selects one Downloads group for preview without preselecting or moving the others', async () => {
  const items = ['A.pdf', 'B.pdf', 'C.jpg'].map((name, index) => ({
    id: String(index),
    name,
    folder: index === 2 ? 'Pictures' : 'Documents',
    bytes: 12,
    status: 'ready',
  }));
  call.mockResolvedValueOnce({ plan: 'opaque', items, skipped: 0, limited: false }).mockResolvedValue(null);
  const w = mount(TidyDownloads, { props: { context } });
  await w.get('button.primary').trigger('click');
  await flushPromises();
  expect(w.findAll('input:checked')).toHaveLength(0);
  await w
    .findAll('button')
    .find((b) => b.text().includes('Select Documents'))!
    .trigger('click');
  expect(w.findAll('input:checked')).toHaveLength(2);
  await w.get('button.primary').trigger('click');
  expect(w.text()).not.toContain('C.jpg');
  expect(w.text()).toContain('Move 2 files');
  expect(call).toHaveBeenCalledOnce();
  w.unmount();
});

function selectedFiles() {
  const drive = sample();
  drive.rows[0]!.largest = [
    { name: 'A.mov', logical: 6e9, allocated: 2e9, files: 1, selection: 'opaque-A' },
    { name: 'B.mov', logical: 7e9, allocated: 3e9, files: 1, selection: 'opaque-B' },
    { name: 'C.mov', logical: 8e9, allocated: 1e9, files: 1, selection: 'opaque-C' },
  ];
  return mount(LargeFiles, {
    props: { context, shrink: true },
    global: { provide: { [folderControls as symbol]: { drive, personal: true, libraries: true } } },
  });
}

it('requests one containing folder with only the ticked tokens and forwards verified files to Shrink', async () => {
  const w = selectedFiles();
  await w.get('input[aria-label="Select B.mov"]').setValue(true);
  await w.get('input[aria-label="Select A.mov"]').setValue(true);
  expect(w.text()).toContain('folder containing the selected files once');
  expect(call).not.toHaveBeenCalled();
  const picked = [
    { name: 'B.mov', bytes: 7e9, handle: 'fresh-B' },
    { name: 'A.mov', bytes: 6e9, handle: 'fresh-A' },
  ];
  call.mockResolvedValueOnce(picked);
  await w.get('button.primary').trigger('click');
  await flushPromises();
  expect(call).toHaveBeenCalledExactlyOnceWith('careSelectedFiles', { tokens: ['opaque-A', 'opaque-B'] });
  expect(openTool).toHaveBeenCalledExactlyOnceWith('convert-video', picked);
  w.unmount();
});

it('does not silently fall back to another picker after cancellation, identity failure, or a stale result', async () => {
  const w = selectedFiles();
  await w.get('input[aria-label="Select A.mov"]').setValue(true);
  call.mockResolvedValue(null);
  call.mockResolvedValueOnce([]);
  const confirm = () => w.get('button.primary').trigger('click');
  await confirm();
  await flushPromises();
  call.mockRejectedValueOnce(new Error('input changed'));
  await confirm();
  await flushPromises();
  expect(w.get('[role=status]').text()).toContain('Could not open');
  call.mockResolvedValueOnce([{ name: 'A.mov', bytes: 1, handle: 'changed' }]);
  await confirm();
  await flushPromises();
  expect(call).toHaveBeenLastCalledWith('forget', { handles: ['changed'] });
  let complete!: (r: unknown) => void;
  call.mockImplementationOnce(() => new Promise((r) => (complete = r)));
  await confirm();
  await w.setProps({ context: { ...context, visible: false } });
  complete([{ name: 'A.mov', bytes: 6e9, handle: 'late' }]);
  await flushPromises();
  expect(call).toHaveBeenLastCalledWith('forget', { handles: ['late'] });
  expect(call.mock.calls.filter(([name]) => name === 'careSelectedFiles')).toHaveLength(4);
  expect(call.mock.calls.every(([name]) => name === 'careSelectedFiles' || name === 'forget')).toBe(true);
  expect(openTool).not.toHaveBeenCalled();
  w.unmount();
});

it('keeps the saved map in view until the complete reading replaces it', async () => {
  settings.careFolderChoice = true;
  settings.careSaveMap = true;
  const named = (name: string, continuing: boolean, free: number) => {
    const reading = sample();
    return {
      ...reading,
      free,
      rows: [asRow({ name, logical: 70e9, allocated: 70e9, files: 4 })],
      space: { ...reading.space!, continuing },
    };
  };
  let finish!: (value: unknown) => void;
  const complete = () => new Promise((resolve) => (finish = resolve));
  call.mockImplementation(async (name: string) => {
    if (name === 'careSavedMap') return { savedAt: 5, map: named('Saved films', false, 30e9) };
    if (name === 'careSpace') return named('First few files', true, 20e9);
    return name === 'careSpaceDeep' ? complete() : null;
  });
  let review!: ReturnType<typeof useCareReview>;
  const wrapper = mount(
    defineComponent({
      setup() {
        review = useCareReview(
          'drive',
          computed(() => true),
        );
        return () => h('div');
      },
    }),
  );
  const row = () => review.drive.value?.rows[0]?.name;
  await review.mapDrive();
  await flushPromises();
  expect(row()).toBe('Saved films');
  expect(review.drive.value?.free).toBe(20e9);
  finish(named('All films', false, 20e9));
  await flushPromises();
  expect(row()).toBe('All films');
  wrapper.unmount();
  settings.careSaveMap = undefined;
});
