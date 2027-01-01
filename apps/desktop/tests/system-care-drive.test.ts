import SpaceActions from '@/components/system-care/storage/SpaceActions.vue';
import { driveTiles } from '@/lib/system-care/storage/analytics';
import { computed, defineComponent, h, nextTick } from 'vue';
import { flushPromises, mount } from '@vue/test-utils';
import { settings } from '@/lib/store';
import { beforeEach, afterEach, expect, it, vi } from 'vitest';
import type { CareFolder } from '@/bindings/CareFolder';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { asRow, grew, towardsGoal, volume } from '@/lib/system-care/storage/drive';
import { useCareReview } from '@/lib/system-care/review';
import DriveMap from '@/components/system-care/storage/DriveMap.vue';
import DuplicateReview from '@/components/system-care/storage/DuplicateReview.vue';

const mocks = vi.hoisted(() => ({ call: vi.fn(), add: vi.fn(), review: vi.fn(), toggle: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: mocks.call }));
vi.mock('@/lib/system-care/sharedPlan', () => ({
  useCarePlan: () => ({
    groups: {
      value: [
        {
          name: 'Compiled scripts',
          key: 'cache',
          kind: 'cleanup',
          selected: false,
          bytes: 12e9,
          picked: 0,
          safety: 'Rebuilds itself',
        },
      ],
    },
    amount: { value: 0 },
    add: mocks.add,
    review: mocks.review,
    toggle: mocks.toggle,
  }),
}));
beforeEach(() => {
  settings.careFolderChoice = false;
});
afterEach(() => {
  settings.careFolderChoice = undefined;
  vi.resetAllMocks();
});
const folder: CareFolder = {
  free: 12e9,
  capacity: 40e9,
  logical: 1000,
  files: 1,
  directories: 1,
  skipped: 0,
  linked: 0,
  truncated: false,
  samePool: null,
  allocated: null,
  rows: [
    {
      ...asRow({ name: 'App caches', files: 1, logical: 1000 }),
      directory: true,
      breakdown: [{ name: 'Documents', files: 1, logical: 1000 }],
    },
  ],
};
const context: SystemCareContext = {
  tabId: 'test',
  revision: 1,
  folder: null,
  visible: true,
  error: '',
  busy: false,
  snapshot: null,
};
it('stops at the goal without selecting downloads, copies, partial groups or leftovers', () => {
  const base = { key: 'cache', bytes: 12e9, kind: 'cleanup', safety: 'Rebuilds itself', selected: false, picked: 0 };
  const groups = [
    base,
    { ...base, key: 'big', bytes: 24e9 },
    { ...base, key: 'download', safety: 'Rebuilds at a cost', bytes: 10e9 },
    { ...base, key: 'copy', kind: 'copies', bytes: 10e9 },
    { ...base, key: 'left', kind: 'leftovers', bytes: 10e9 },
    { ...base, key: 'partial', picked: 1, bytes: 10e9 },
  ];
  expect(towardsGoal(groups, 10e9, 0)).toEqual(['cache']);
  expect(towardsGoal(groups, 20e9, 0)).toEqual(['big']);
  expect(towardsGoal(groups, 37e9, 0)).toEqual(['big', 'cache']);
  expect(towardsGoal(groups, 10e9, 10e9)).toEqual([]);
  expect(towardsGoal(groups, NaN, 0)).toEqual([]);
});

it('distinguishes a full drive, an unavailable reading and incomplete growth', () => {
  expect(volume({ ...folder, free: 0 })?.percent).toBe(100);
  expect(volume({ ...folder, free: null })).toBeNull();
  expect(volume({ ...folder, free: 50e9 })).toBeNull();
  const next = { ...folder, rows: [{ ...folder.rows[0]!, logical: 4000 }] };
  expect(grew(folder, next)).toEqual([{ name: 'App caches', bytes: 3000 }]);
  expect(grew({ ...folder, skipped: 1 }, next)).toEqual([]);
  expect(grew(folder, { ...next, truncated: true })).toEqual([]);
  expect(grew(folder, { ...next, capacity: 80e9 })).toEqual([]);
});

it('opens a measured map without a picker and enters blocks without another scan', async () => {
  mocks.call.mockImplementation(async (name: string) => (name === 'careSpace' ? folder : null));
  const wrapper = mount(
    defineComponent({
      setup() {
        useCareReview(
          'test',
          computed(() => true),
        );
        return () => h(DriveMap, { context, tasks: [], active: true });
      },
    }),
  );
  await flushPromises();
  expect(mocks.call).toHaveBeenCalledWith('careSpace', { personal: false, id: expect.any(String) });
  expect(mocks.call).not.toHaveBeenCalledWith('pickCareFolder');
  await wrapper.get('.block').trigger('click');
  expect(wrapper.text()).toContain('Documents');
  expect(mocks.call.mock.calls.filter(([name]) => name === 'careSpace')).toHaveLength(1);
  await wrapper.get('.goal button').trigger('click');
  expect(mocks.toggle).not.toHaveBeenCalled();
  await wrapper.get('.summary button').trigger('click');
  expect(mocks.toggle).toHaveBeenCalledWith('cache');
  settings.careFolderChoice = undefined;
  await flushPromises();
  await wrapper.get('[data-testid=sc-allow-folders]').trigger('click');
  await flushPromises();
  expect(mocks.call).toHaveBeenLastCalledWith('careSpace', { personal: true, libraries: true, id: expect.any(String) });
  settings.careFolderChoice = false;
  await flushPromises();
  expect(mocks.call).toHaveBeenLastCalledWith('careSpace', { personal: false, id: expect.any(String) });
  wrapper.unmount();
});

it('removes a previously available capacity and map when the drive becomes unavailable', async () => {
  let connected = true;
  mocks.call.mockImplementation(async (name: string) => {
    if (name !== 'careSpace') return null;
    if (!connected) throw new Error('disconnected');
    return folder;
  });
  const wrapper = mount(
    defineComponent({
      setup() {
        useCareReview(
          'test',
          computed(() => true),
        );
        return () => h(DriveMap, { context, tasks: [], active: true });
      },
    }),
  );
  await flushPromises();
  expect(wrapper.text()).toContain('12 GB free');
  connected = false;
  await wrapper
    .findAll('button')
    .find((b) => b.text() === 'Recheck')!
    .trigger('click');
  await flushPromises();
  expect(wrapper.text()).toContain('Could not check the drive');
  expect(wrapper.text()).not.toContain('12 GB free');
  expect(wrapper.find('.block').exists()).toBe(false);
  wrapper.unmount();
});

it('promotes one archive option after detecting a drive without asking to open it', async () => {
  mocks.call.mockImplementation(async (name: string) => (name === 'careSpace' ? { ...folder, externalDrive: true } : null));
  const wrapper = mount(
    defineComponent({
      setup() {
        useCareReview(
          'test',
          computed(() => true),
        );
        return () => h(DriveMap, { context, tasks: [{ id: 'archive', title: 'Compare with an archive' }], active: true });
      },
    }),
  );
  await flushPromises();
  await wrapper.get('[data-testid=sc-space-tools]').trigger('click');
  expect(wrapper.findAll('[data-testid=sc-task-archive]')).toHaveLength(1);
  expect(wrapper.get('[data-testid=sc-task-archive]').text()).toContain('External drive detected');
  expect(mocks.call).not.toHaveBeenCalledWith('pickCareFolder');
  await wrapper.get('[data-testid=sc-space-action-tidy]').trigger('click');
  expect(wrapper.get('h2').text()).toBe('Space Map');
  wrapper.unmount();
});

it('requires an explicit keeper and a separate tick before a verified copy is added', async () => {
  const proposal = { plan: 'verified', items: [{ id: 'copy' }] };
  mocks.call.mockImplementation(async (name: string) =>
    name === 'careDuplicates'
      ? {
          files: 2,
          checked: 2,
          groups: 1,
          empty: 0,
          skipped: 0,
          linked: 0,
          truncated: false,
          photoSkipped: 0,
          similar: [],
          exact: [
            {
              count: 2,
              bytes: 6,
              members: [
                { name: 'one', folder: null, token: 'A' },
                { name: 'two', folder: null, token: 'B' },
              ],
            },
          ],
        }
      : proposal,
  );
  mocks.add.mockReturnValue(true);
  const wrapper = mount(DuplicateReview, { props: { context: { ...context, folder: { grant: 'issued', name: 'Selected' } } } });
  await wrapper.get('[data-testid=sc-compare]').trigger('click');
  await flushPromises();
  const review = wrapper.get('[data-testid=sc-review-exact]');
  expect(review.attributes('disabled')).toBeDefined();
  const move = wrapper.get('input[aria-label="Move one to Recovery"]');
  expect(move.attributes('disabled')).toBeDefined();
  await wrapper.get('input[aria-label="Keep two in selected folder"]').setValue();
  await move.setValue(true);
  await nextTick();
  expect(mocks.add).not.toHaveBeenCalled();
  await review.trigger('click');
  await flushPromises();
  expect(mocks.call).toHaveBeenLastCalledWith('careCopyReview', { id: expect.any(String), grant: 'issued', members: ['B', 'A'] });
  expect(mocks.add).toHaveBeenCalledWith('copies', proposal, ['copy']);
  expect(mocks.review).toHaveBeenCalledOnce();
  expect(mocks.call).not.toHaveBeenCalledWith('careApply', expect.anything());
  wrapper.unmount();
});

it('reviews several groups at once and requires fresh selections after filtering', async () => {
  const members = (a: string, b: string) => ({
    bytes: 6,
    count: 2,
    members: [
      { name: a, token: a, folder: null },
      { name: b, token: b, folder: null },
    ],
  });
  const comparison = {
    files: 4,
    checked: 4,
    groups: 2,
    empty: 0,
    skipped: 0,
    linked: 0,
    truncated: false,
    photoSkipped: 0,
    similar: [],
    exact: [members('A', 'B'), members('C', 'D')],
  };
  const proposal = { plan: 'both', items: [{ id: 'one' }, { id: 'two' }] };
  mocks.call.mockImplementation(async (name: string) => (name === 'careDuplicates' ? comparison : proposal));
  mocks.add.mockReturnValue(true);
  const wrapper = mount(DuplicateReview, { props: { context: { ...context, folder: { grant: 'issued', name: 'Selected' } } } });
  await wrapper.get('[data-testid=sc-compare]').trigger('click');
  await flushPromises();
  for (const [keep, move] of [
    ['B', 'A'],
    ['D', 'C'],
  ]) {
    await wrapper.get('input[aria-label="Keep ' + keep + ' in selected folder"]').setValue();
    await wrapper.get('input[aria-label="Move ' + move + ' to Recovery"]').setValue(true);
  }
  const action = wrapper.get('[data-testid=sc-review-exact]');
  const search = wrapper.get('input[type=search]');
  await search.setValue('A');
  expect(action.attributes('disabled')).toBeDefined();
  await search.setValue('');
  for (const name of ['A', 'C']) await wrapper.get('input[aria-label="Move ' + name + ' to Recovery"]').setValue(true);
  await action.trigger('click');
  await flushPromises();
  expect(mocks.call).toHaveBeenLastCalledWith('careCopyReview', {
    id: expect.any(String),
    grant: 'issued',
    members: ['B', 'A'],
    additional: [['D', 'C']],
  });
  expect(mocks.add).toHaveBeenCalledWith('copies', proposal, ['one', 'two']);
  wrapper.unmount();
});

it('omits narrow slivers from the visible blocks without changing the source reading', () => {
  const rows = [asRow({ name: 'one', logical: 98, files: 1 }), asRow({ name: 'two', logical: 2, files: 1 })];
  expect(driveTiles(rows).map((t) => [t.size, t.width])).toEqual([[98, 100]]);
  expect(rows.length).toBe(2);
  expect(driveTiles([{ ...rows[0]!, logical: 6 }, rows[1]!]).map((t) => t.width)).toEqual([75, 25]);
});

it('compares file sizes without retaining handles or requiring content inspection', async () => {
  const sample = { name: 'Document.pdf', handle: 'a', bytes: 8000, info: null, error: null };
  mocks.call
    .mockResolvedValueOnce([sample, { ...sample, name: 'Smaller.pdf', handle: 'b', bytes: 5500 }])
    .mockResolvedValueOnce(null);
  const wrapper = mount(SpaceActions, { props: { mode: 'shrink', context } });
  await wrapper
    .findAll('button')
    .find((b) => b.text() === 'Compare two file sizes')!
    .trigger('click');
  await flushPromises();
  expect(wrapper.text()).toContain('2.5 KB smaller');
  expect(wrapper.text()).toContain('Compare PDF pages');
  expect(mocks.call.mock.calls.map(([name]) => name)).toEqual(['pickFiles', 'forget']);
  expect(mocks.call).toHaveBeenLastCalledWith('forget', { handles: ['a', 'b'] });
  // The result is still there after a look at another tab.
  await wrapper.setProps({ context: { ...context, visible: false } });
  await wrapper.setProps({ context });
  expect(wrapper.text()).toContain('2.5 KB smaller');
  wrapper.unmount();
});

it('previews Downloads by kind and name without renaming or moving anything', async () => {
  const downloads = { ...folder.rows[0]!, name: 'Downloads', largest: [{ name: 'Draft.txt', logical: 1000, files: 1 }] };
  const wrapper = mount(SpaceActions, { props: { mode: 'tidy', context, downloads } });
  expect(wrapper.text()).toContain('Documents');
  expect(wrapper.text()).not.toContain('Draft.txt');
  await wrapper
    .findAll('button')
    .find((b) => b.text().includes('Before'))!
    .trigger('click');
  expect(wrapper.text()).toContain('Draft.txt');
  expect(mocks.call).not.toHaveBeenCalled();
  wrapper.unmount();
});

it('filters an opted-in reading for installers without asserting they were used', async () => {
  const included = {
    ...folder,
    rows: [
      {
        ...folder.rows[0]!,
        name: 'Downloads',
        largest: [
          { name: 'Phone.jpg', logical: 600, files: 1 },
          { name: 'Editor.pkg', logical: 400, files: 1 },
        ],
      },
    ],
  };
  mocks.call.mockImplementation(async (name: string, request?: { personal: boolean }) =>
    name === 'careSpace' ? (request?.personal ? included : folder) : null,
  );
  const wrapper = mount(
    defineComponent({
      setup() {
        useCareReview(
          'test',
          computed(() => true),
        );
        return () => h(DriveMap, { context, tasks: [{ id: 'large', title: 'Find large files' }], active: true });
      },
    }),
  );
  await flushPromises();
  await wrapper.get('[data-testid=sc-space-tools]').trigger('click');
  await wrapper.get('[data-testid=sc-task-large]').trigger('click');
  const list = wrapper.get('[data-testid=sc-space-large]');
  expect(list.text()).not.toContain('Editor.pkg');
  settings.careFolderChoice = true;
  await flushPromises();
  expect(list.text()).toContain('Phone.jpg');
  await list
    .findAll('button')
    .find((b) => b.text() === 'Installers')!
    .trigger('click');
  expect(list.text()).not.toContain('Phone.jpg');
  expect(list.text()).toContain('Editor.pkg');
  expect(list.text()).toContain('cannot tell');
  expect(mocks.call.mock.calls.every(([name]) => name === 'careSpace' || name === 'systemCare')).toBe(true);
  wrapper.unmount();
});

it('opens folders with a trail, asks before the Trash and keeps a place that always stays', async () => {
  settings.careFolderChoice = true;
  const entry = { token: 't1', name: 'Old trips', directory: true, logical: 5e6, files: 12, canTrash: true, left: false };
  const view = {
    trail: [{ token: 'home', name: 'Home' }],
    entries: [entry, { ...entry, token: 't2', name: 'Library', canTrash: false }],
    totalBytes: 6e6,
    truncated: false,
    skipped: 2,
    more: 3,
    unread: false,
  };
  mocks.call.mockImplementation(async (name: string) => (name === 'careMapBrowse' ? view : null));
  const wrapper = mount(DriveMap, {
    props: { active: true, tasks: [], context },
    attachTo: document.body,
  });
  await wrapper.get('[data-testid=sc-browse-folders]').trigger('click');
  await flushPromises();
  const text = wrapper.get('[data-testid=sc-map-browser]').text();
  expect(text).toContain('At least');
  expect(text).toContain('2 items could not be read');
  expect(text).toContain('3 smaller items not shown');
  expect(wrapper.findAll('[data-testid=sc-map-trash]')).toHaveLength(1);

  await wrapper.get('[data-testid=sc-map-trash]').trigger('click');
  expect(mocks.call.mock.calls.some(([name]) => name === 'careMapAct')).toBe(false);
  document.querySelector<HTMLButtonElement>('[data-testid=sc-map-trash-confirm]')!.click();
  await flushPromises();
  expect(mocks.call).toHaveBeenCalledWith('careMapAct', { token: 't1', action: 'trash' });

  view.entries = [{ ...entry, left: true, canTrash: false }];
  await wrapper.get('[data-testid=sc-map-leave]').trigger('click');
  await flushPromises();
  expect(mocks.call).toHaveBeenCalledWith('careMapAct', { token: 't1', action: 'leave' });
  expect(wrapper.get('[data-testid=sc-map-leave]').text()).toBe('Offer again');
  expect(wrapper.find('[data-testid=sc-map-trash]').exists()).toBe(false);
  wrapper.unmount();
});

it('keeps a finished move true when the list can not be read again, and stops a long count', async () => {
  settings.careFolderChoice = true;
  const entry = { token: 't1', name: 'Old trips', directory: true, logical: 5e6, files: 12, canTrash: true, left: false };
  const view = {
    trail: [{ token: 'home', name: 'Home' }],
    entries: [entry],
    totalBytes: 5e6,
    truncated: false,
    skipped: 0,
    more: 0,
    unread: false,
  };
  let browse: () => unknown = () => view;
  mocks.call.mockImplementation(async (name: string) => (name === 'careMapBrowse' ? browse() : null));
  const wrapper = mount(DriveMap, { props: { active: true, tasks: [], context }, attachTo: document.body });
  await wrapper.get('[data-testid=sc-browse-folders]').trigger('click');
  await flushPromises();
  browse = () => Promise.reject(new Error('drive went away'));
  await wrapper.get('[data-testid=sc-map-trash]').trigger('click');
  document.querySelector<HTMLButtonElement>('[data-testid=sc-map-trash-confirm]')!.click();
  await flushPromises();
  expect(wrapper.get('[data-testid=sc-browse-status]').text()).toContain('Moved Old trips to');
  expect(wrapper.text()).not.toContain('stays in place');

  browse = () => new Promise(() => {});
  await wrapper
    .findAll('button')
    .find((b) => b.text().startsWith('Old trips'))!
    .trigger('click');
  await wrapper.get('[data-testid=sc-browse-stop]').trigger('click');
  expect(mocks.call).toHaveBeenCalledWith('cancelSystemCare', { id: expect.any(String) });
  expect(wrapper.get('[data-testid=sc-browse-status]').text()).toContain('Stopped');
  wrapper.unmount();
});

it('asks before it puts a damaged list of places aside', async () => {
  settings.careFolderChoice = true;
  const view = {
    trail: [{ token: 'home', name: 'Home' }],
    entries: [],
    totalBytes: 0,
    truncated: false,
    skipped: 0,
    more: 0,
    unread: true,
  };
  mocks.call.mockImplementation(async (name: string) => (name === 'careMapBrowse' ? view : null));
  const wrapper = mount(DriveMap, { props: { active: true, tasks: [], context } });
  await wrapper.get('[data-testid=sc-browse-folders]').trigger('click');
  await flushPromises();
  expect(mocks.call.mock.calls.some(([name]) => name === 'careMapAct')).toBe(false);
  await wrapper.get('[data-testid=sc-left-renew]').trigger('click');
  expect(mocks.call).toHaveBeenCalledWith('careMapAct', { token: '', action: 'renew' });
  wrapper.unmount();
});
