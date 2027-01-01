import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import ArchiveReview from '@/components/system-care/storage/ArchiveReview.vue';
import type { CareArchiveComparison } from '@/bindings/CareArchiveComparison';
import type { SystemCareContext } from '@/lib/system-care/contract';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));
afterEach(() => vi.resetAllMocks());

const context: SystemCareContext = {
  tabId: 'archive',
  revision: 1,
  visible: true,
  recursive: true,
  busy: false,
  error: '',
  folder: { name: 'Working', grant: 'private-work' },
  snapshot: { folder: { files: 3, logical: 228 }, observedAt: 100 } as SystemCareContext['snapshot'],
};
const picked = { name: 'Spare', grant: 'private-archive', folder: true };
const report: CareArchiveComparison = {
  same: 1,
  different: 1,
  working: 1,
  archive: 0,
  linked: 0,
  unchecked: 0,
  skipped: 2,
  limited: false,
  rows: [
    { name: 'Draft.pdf', folder: null, working: 76, archive: 76, status: 'different', other: null },
    { name: 'Copy.pdf', folder: null, working: 76, archive: 76, status: 'same', other: null },
    { name: 'Photo.jpg', folder: 'Trip', working: 76, archive: null, status: 'working', other: 'Other name.jpg' },
  ],
};

it('reads contents with a distinct Care grant, filters verified results and forgets the second grant', async () => {
  read.mockResolvedValueOnce(picked).mockResolvedValueOnce(report).mockResolvedValue(null);
  const w = mount(ArchiveReview, { props: { context } });
  expect(read).not.toHaveBeenCalled();
  await w.get('[data-testid=sc-archive-content]').trigger('click');
  await flushPromises();
  expect(read.mock.calls).toEqual([
    ['pickCareFolder'],
    ['careCompareArchive', { id: expect.any(String), grant: 'private-work', archive: 'private-archive', recursive: true }],
    ['forgetCareFolder', { grant: 'private-archive' }],
  ]);
  expect(w.html()).not.toContain('private-');
  expect(w.text()).toContain('Partial check');
  expect(w.text()).toContain('Other name.jpg');
  await w
    .findAll('.filters button')
    .find((b) => b.text().includes('Different content'))!
    .trigger('click');
  expect(w.findAll('tbody tr')).toHaveLength(1);
  expect(w.get('tbody').text()).toContain('Draft.pdf');
  await w.setProps({ context: { ...context, revision: 2 } });
  expect(w.text()).not.toContain('Draft.pdf');
  w.unmount();
});

it('finishes a content comparison behind another tab, and stops it for another folder', async () => {
  let finish!: (value: CareArchiveComparison) => void;
  const start = async () => {
    read
      .mockReset()
      .mockResolvedValueOnce(picked)
      .mockReturnValueOnce(new Promise((r) => (finish = r)))
      .mockResolvedValue(null);
    await w.get('[data-testid=sc-archive-content]').trigger('click');
    await flushPromises();
  };
  const w = mount(ArchiveReview, { props: { context } });
  await start();
  await w.setProps({ context: { ...context, visible: false } });
  expect(read).not.toHaveBeenCalledWith('cancelSystemCare', expect.anything());
  finish(report);
  await flushPromises();
  await w.setProps({ context });
  expect(w.text()).toContain('Draft.pdf');
  await start();
  const id = read.mock.calls[1]![1].id;
  await w.setProps({ context: { ...context, revision: 2 } });
  expect(read).toHaveBeenLastCalledWith('cancelSystemCare', { id });
  finish(report);
  await flushPromises();
  expect(read).toHaveBeenLastCalledWith('forgetCareFolder', { grant: 'private-archive' });
  expect(w.text()).not.toContain('Draft.pdf');
  expect(w.text()).not.toContain('Spare');
  w.unmount();
});

it('displays no misleading matches for a disconnected or rejected archive', async () => {
  read.mockResolvedValueOnce(picked).mockRejectedValueOnce(new Error('disconnected')).mockResolvedValue(null);
  const w = mount(ArchiveReview, { props: { context } });
  await w.get('[data-testid=sc-archive-content]').trigger('click');
  await flushPromises();
  expect(w.text()).toContain('Could not check the archive');
  expect(w.find('table').exists()).toBe(false);
  expect(read).toHaveBeenLastCalledWith('forgetCareFolder', { grant: 'private-archive' });
  w.unmount();
});
