import { settings as accessSettings } from '@/lib/store';
import { beforeEach as prepareMap } from 'vitest';
import { computed, defineComponent, h, nextTick } from 'vue';
import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import type { CareRow } from '@/bindings/CareRow';
import type { CareFolder } from '@/bindings/CareFolder';
import StoragePanel from '@/components/system-care/storage/StoragePanel.vue';
import PhotoCompare from '@/components/system-care/storage/PhotoCompare.vue';
import { useCareReview } from '@/lib/system-care/review';
import { comparisonPoint, entries, record, tileLabel } from '@/lib/system-care/storage/model';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));
afterEach(() => {
  vi.useRealTimers();
  read.mockReset();
});

const now = 500 * 86_400_000;
const installer: CareRow = {
  name: 'editor.pkg',
  modified: 100,
  files: 1,
  logical: 120 * 1024 ** 2,
  allocated: null,
  skipped: 0,
  directory: false,
};
const project: CareRow = {
  ...installer,
  name: 'Notebook',
  project: true,
  directory: true,
  token: 'opaque-row',
  parts: [500, 400],
};
const folder: CareFolder = {
  rows: [project],
  logical: project.logical,
  files: 1,
  directories: 1,
  allocated: null,
  skipped: 0,
  linked: 0,
  truncated: false,
  free: 400,
  capacity: 800,
  samePool: null,
};

it('filters by measured age, name and project evidence and refuses to guess missing dates', () => {
  const rows = [installer, { ...installer, modified: now + 1 }, { ...installer, modified: undefined }, project];
  expect(entries(rows, '', 'installers', 'logical', false, now)).toEqual([installer]);
  expect(entries(rows, '', 'old', 'logical', false, now)).toEqual([installer]);
  expect(entries(rows, '', 'projects', 'logical', false, now)).toEqual([project]);
  expect(entries(rows, '', 'downloads', 'logical', false, now)).toEqual([]);
  expect(entries(rows, '', 'downloads', 'logical', false, now, true)).toHaveLength(4);
  expect(tileLabel(project, 'growth', now, new Map([[project.name, 50]])).text).toBe('50 B more');
  expect(tileLabel(rows[1]!, 'age', now, null).text).toBe('Date unknown');
});

it('compares totals only when smaller entries were counted outside the listing', () => {
  const partial = { ...folder, omitted: 19, truncated: true };
  expect(comparisonPoint(now, partial)).toEqual({ at: now, logical: folder.logical, rows: null });
  expect(record([], now, partial)[0]?.partial).toBe(false);
  expect(comparisonPoint(now, { ...partial, scanLimited: true })).toBeNull();
  expect(comparisonPoint(now, { ...partial, skipped: 1 })).toBeNull();
});

function mountReview() {
  return mount(
    defineComponent({
      setup() {
        const review = useCareReview(
          'test',
          computed(() => true),
        );
        return () =>
          h(StoragePanel, {
            context: {
              tabId: 'test',
              revision: review.revision.value,
              visible: true,
              busy: review.busy.value,
              error: review.error.value,
              recursive: review.recursive.value,
              folder: review.folder.value,
              snapshot: review.snapshot.value,
            },
            onRequest: (action) => {
              if (action.type === 'choose-folder') void review.chooseFolder();
              if (action.type === 'cancel') review.cancel();
            },
          });
      },
    }),
  );
}

it('keeps unavailable file totals and unreadable Recovery separate from empty results', async () => {
  const panel = mount(StoragePanel, {
    props: {
      context: {
        visible: true,
        tabId: 'test',
        revision: 1,
        busy: false,
        error: '',
        folder: { grant: 'key', name: 'Review' },
        snapshot: {
          observedAt: now,
          folder: { ...folder, skipped: 1, files: 0, logical: 0, allocated: 0, rows: [] },
        } as unknown as import('@/bindings/SystemCareSnapshot').SystemCareSnapshot,
      },
    },
  });
  await panel.get('[data-testid=sc-space-tools]').trigger('click');
  await panel.get('[data-testid=sc-task-large]').trigger('click');
  expect(panel.text()).toContain('Size not known');
  expect(panel.text()).not.toContain('0 B in this list');
  read.mockResolvedValueOnce({ batches: [], unavailable: 1 });
  await panel.get('[data-testid=sc-held]').trigger('click');
  await flushPromises();
  expect(panel.text()).toContain('Recovery size unknown');
  expect(panel.text()).not.toContain('0 B in Recovery');
  panel.unmount();
});

it('opens a child by opaque token, keeps the root protected and releases the nested grant on return', async () => {
  read.mockImplementation(async (cmd: string, args?: { grant?: string }) => {
    if (cmd === 'pickCareFolder') return { name: 'Selected', grant: 'opaque-root', folder: true };
    if (cmd === 'enterCareFolder') return { name: 'Notebook', grant: 'opaque-child', folder: true };
    if (cmd === 'careReference') return true;
    if (cmd === 'systemCare')
      return {
        observedAt: now,
        folder: args?.grant === 'opaque-child' ? { ...folder, rows: [installer] } : args?.grant ? folder : null,
      };
    return null;
  });
  const panel = mountReview();
  await flushPromises();
  await panel.get('[data-testid=sc-choose-folder]').trigger('click');
  await flushPromises();
  expect(panel.get('.inner').findAll('i').length).toBeGreaterThan(1);
  await panel.get('[data-testid=sc-reference]').trigger('click');
  await flushPromises();
  expect(read).toHaveBeenCalledWith('careReference', { grant: 'opaque-root', protect: true });
  await panel.get('[data-testid=sc-drill]').trigger('click');
  await flushPromises();
  expect(read).toHaveBeenCalledWith('enterCareFolder', { grant: 'opaque-root', token: 'opaque-row' });
  expect(panel.text()).toContain('Reference protected');
  expect(panel.get('tbody').text()).toContain('editor.pkg');
  expect(panel.html()).not.toContain('opaque-');
  await panel.get('[aria-label="Parent folders"] button').trigger('click');
  await flushPromises();
  expect(read).toHaveBeenCalledWith('forgetCareFolder', { grant: 'opaque-child' });
  expect(panel.get('tbody').text()).toContain('Notebook');
  panel.unmount();
  expect(read).toHaveBeenCalledWith('forgetCareFolder', { grant: 'opaque-root' });
});

it('shows live counts, pauses and cancels, then discards a late result without polling again', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  let finish!: (value: unknown) => void;
  read.mockImplementation(async (cmd: string, args?: { grant?: string; paused?: boolean }) => {
    if (cmd === 'pickCareFolder') return { name: 'Test', folder: true, grant: 'chosen' };
    if (cmd === 'systemCare')
      return args?.grant
        ? new Promise((resolve) => {
            finish = resolve;
          })
        : { observedAt: now, folder: null };
    if (cmd === 'careScanProgress') return { logical: 50, directories: 3, files: 4, skipped: 1, paused: !!args?.paused };
    return null;
  });
  const panel = mountReview();
  await flushPromises();
  await panel.get('[data-testid=sc-choose-folder]').trigger('click');
  await flushPromises();
  await vi.advanceTimersByTimeAsync(210);
  const progress = panel.get('[data-testid=sc-scan-progress]');
  expect(progress.text()).toContain('50 B so far');
  await progress.get('[data-testid=sc-scan-pause]').trigger('click');
  await vi.advanceTimersByTimeAsync(250);
  expect(read).toHaveBeenCalledWith('careScanProgress', { id: 'test-2', paused: true });
  expect(progress.text()).toContain('Check paused');
  await progress.get('.quiet').trigger('click');
  await nextTick();
  expect(read).toHaveBeenCalledWith('cancelSystemCare', { id: 'test-2' });
  const calls = read.mock.calls.length;
  finish({ observedAt: now, folder });
  await vi.advanceTimersByTimeAsync(1000);
  expect(read.mock.calls).toHaveLength(calls);
  expect(panel.text()).not.toContain('Notebook');
  expect(panel.find('[data-testid=sc-scan-progress]').exists()).toBe(false);
  panel.unmount();
});

it('switches between previews without losing linked zoom and explains the larger image', async () => {
  const group = [60, 80].map((width) => ({
    width,
    height: 60,
    bytes: 100,
    file: { name: 'pic' + width, folder: null },
    dataUrl: 'data:image/png;base64,AAAA',
    difference: 2,
    shapes: false,
  }));
  const panel = mount(PhotoCompare, { props: { group } });
  expect(panel.text()).toContain('keeping the right photo');
  expect(panel.get('.stage').classes()).toContain('paired');
  await panel.get('.controls input').setValue('2');
  await panel.get('[aria-label="Compare photos"] button:last-child').trigger('click');
  expect(panel.get('.stage > div').attributes('style')).toContain('display: none');
  expect(panel.get('img[alt^=Right]').attributes('style')).toContain('scale(2)');
  panel.unmount();
});

prepareMap(() => {
  accessSettings.careFolderChoice = false;
});
