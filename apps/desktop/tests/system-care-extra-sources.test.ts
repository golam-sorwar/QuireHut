import { mount, flushPromises } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import type { CareExtraReview } from '@/bindings/CareExtraReview';
import type { CareFolder } from '@/bindings/CareFolder';
import ExtraSources from '@/components/system-care/cleanup/ExtraSources.vue';
import type { SystemCareContext, SystemCareSnapshot } from '@/lib/system-care/contract';
import { cacheImpact, consequence } from '@/lib/system-care/cleanup/impact';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', () => ({ call: read }));
beforeEach(() => {
  read.mockReset();
});
const context: SystemCareContext = {
  tabId: 'test',
  revision: 1,
  visible: true,
  busy: false,
  error: '',
  snapshot: null,
  folder: null,
};
const reading: CareExtraReview = {
  sources: [
    {
      name: 'LM Studio',
      status: 'Checked',
      bytes: 14000,
      files: 1,
      models: [{ name: 'Sample.gguf', bytes: 14000, modified: null }],
    },
    { name: 'Gradle', status: 'Partial', bytes: 1024, files: 2, models: [] },
    { name: 'NuGet', status: 'Missing or unavailable', bytes: null, files: 0, models: [] },
    { name: 'Slack', status: 'Missing', bytes: null, files: 0, models: [] },
  ],
};

it('only checks model names and app totals on request, and keeps unknown readings distinct', async () => {
  read.mockResolvedValue(reading);
  const review = mount(ExtraSources, { props: { context } });
  expect(read).not.toHaveBeenCalled();
  await review.get('[data-testid=sc-extra-check]').trigger('click');
  await flushPromises();
  expect(read).toHaveBeenCalledExactlyOnceWith('careExtraSources', { id: expect.any(String) });
  expect(review.text()).toContain('Sample.gguf');
  expect(review.text()).toContain('Date unknown');
  expect(review.text()).toContain('14 KB');
  expect(review.text()).toContain('Could not read');
  expect(review.text()).toContain('Standard folder absent');
  expect(review.text()).toContain('Not fully checked');
  expect(review.text()).not.toContain('0 B');
  expect(review.find('input').exists()).toBe(false);
  await review.setProps({ context: { ...context, visible: false } });
  expect(review.text()).not.toContain('Sample.gguf');
  review.unmount();
});

it('cancels the actual request and ignores a late reply', async () => {
  let complete!: (r: CareExtraReview) => void;
  read
    .mockImplementationOnce(
      () =>
        new Promise<CareExtraReview>((resolve) => {
          complete = resolve;
        }),
    )
    .mockResolvedValue(null);
  const review = mount(ExtraSources, { props: { context } });
  await review.get('[data-testid=sc-extra-check]').trigger('click');
  await review.get('[data-testid=sc-extra-stop]').trigger('click');
  expect(read).toHaveBeenLastCalledWith('cancelSystemCare', read.mock.calls[0]![1]);
  complete(reading);
  await flushPromises();
  expect(review.text()).toContain('Check stopped');
  expect(review.text()).not.toContain('Sample.gguf');
  review.unmount();
});

it('keeps project folders read-only and withholds the size of an incomplete build', async () => {
  const review = mount(ExtraSources, { props: { context } });
  await review.get('[data-testid=sc-one-project]').trigger('click');
  await review.get('[data-testid=sc-project-pick]').trigger('click');
  expect(review.emitted('request')?.[0]).toEqual([{ type: 'choose-folder' }]);
  const target = { name: 'target', directory: true, logical: 513, allocated: null, files: 1, skipped: 1 };
  const folder: CareFolder = {
    free: null,
    samePool: null,
    logical: 1539,
    allocated: null,
    files: 3,
    directories: 2,
    skipped: 1,
    linked: 0,
    truncated: false,
    rows: [target, { ...target, name: 'node_modules', skipped: 0 }, { ...target, name: 'private' }],
  };
  const snapshot = { folder } as SystemCareSnapshot;
  await review.setProps({
    context: { ...context, revision: 2, recursive: true, folder: { grant: 'opaque', name: 'Project' }, snapshot },
  });
  expect(review.text()).toContain('Size not known');
  expect(review.text()).toContain('513 B');
  expect(review.text()).not.toContain('private');
  expect(review.text()).not.toContain('opaque');
  expect(review.find('input').exists()).toBe(false);
  await review.get('[data-testid=sc-project-map]').trigger('click');
  expect(review.emitted('request')?.at(-1)).toEqual([{ type: 'navigate', section: 'storage', task: 'large' }]);
  expect(read).not.toHaveBeenCalled();
  review.unmount();
});

it.each(['Cargo downloads', 'Go module downloads', 'Composer downloads'])(
  'protects %s until the offline choice changes',
  (source) => {
    const item = {
      id: 'opaque',
      name: 'Example',
      keeper: null,
      bytes: 1024,
      modified: 200,
      source,
      decision: {
        eligible: true,
        suggested: false,
        reversible: true,
        destination: 'recovery',
        reason: 'Review first.',
        group: 'packages',
        discardable: true,
        typed: true,
      } as const,
    };
    expect(cacheImpact([item], new Set(), true, 0, 1000).blocked.has(0)).toBe(true);
    expect(cacheImpact([item], new Set(), false, 0, 1000).blocked.has(0)).toBe(false);
    expect(cacheImpact([item], new Set([source]), false, 0, 1000).blocked.has(0)).toBe(true);
    expect(consequence(source, false, false)).toContain('Offline');
  },
);
