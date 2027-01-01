import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { CareDuplicates } from '@/bindings/CareDuplicates';
import { settings } from '@/lib/store';
import DuplicateReview from '@/components/system-care/storage/DuplicateReview.vue';
import StoragePanel from '@/components/system-care/storage/StoragePanel.vue';
import type { SystemCareContext, SystemCareSnapshot } from '@/lib/system-care/contract';
import {
  comparisonPoint,
  entries,
  fat32Limit,
  freeChange,
  growth,
  record,
  sizeLabel,
  windowsNameIssue,
} from '@/lib/system-care/storage/model';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));
afterEach(() => {
  read.mockReset();
});

const GiB = 2 ** 30;
const folder: NonNullable<SystemCareSnapshot['folder']> = {
  free: 12 * GiB,
  samePool: true,
  logical: 16 * GiB,
  allocated: null,
  files: 4,
  directories: 1,
  skipped: 2,
  linked: 1,
  truncated: true,
  rows: [
    { name: 'movie', directory: false, logical: 5 * GiB, allocated: null, files: 1, skipped: 0 },
    { name: 'Projects', directory: true, logical: 6 * GiB, allocated: GiB, files: 2, skipped: 2 },
    { name: 'movie', directory: false, logical: 5 * GiB, allocated: 5 * GiB, files: 1, skipped: 0 },
  ],
};

function context(measured = folder, observedAt = 1): SystemCareContext {
  return {
    tabId: 'test',
    visible: true,
    busy: false,
    error: '',
    revision: observedAt,
    folder: { name: 'Selection', grant: 'a' },
    snapshot: {
      observedAt,
      platform: 'linux',
      version: '1',
      scratchFree: 12 * GiB,
      scratchMissing: false,
      temporaryBytes: 0,
      recoveryCount: 0,
      captureCount: 0,
      unsavedCount: 0,
      activeCount: 0,
      draftCount: 0,
      reservedMemoryMiB: 0,
      encoderSlots: 0,
      keepRecents: true,
      keepUnsaved: true,
      mailAutoStart: null,
      onBattery: null,
      freeMemoryMiB: null,
      cores: 4,
      folder: measured,
    },
  };
}

describe('Storage observations', () => {
  it('preserves independent files with matching labels and puts unknown allocations last', () => {
    expect(entries(folder.rows, 'MoViE', 'files', 'name', true)).toHaveLength(2);
    for (const ascending of [true, false]) {
      expect(entries(folder.rows, '', 'all', 'allocated', ascending).at(-1)?.allocated).toBeNull();
    }
    expect(entries(folder.rows, '', 'skipped', 'files', true)).toEqual([folder.rows[1]]);
    expect(folder.rows[0]?.allocated).toBeNull();
    expect(sizeLabel(0)).toBe('0 B');
    for (const invalid of [null, -1, 1.1, 2 ** 53]) expect(sizeLabel(invalid)).toBe('Unknown');
  });

  it('keeps bounded, path-free totals and compares only sequential known readings', () => {
    const first = record([], 1, folder);
    expect(first[0]).toEqual({ at: 1, logical: 16 * GiB, free: 12 * GiB, partial: true });
    expect(freeChange(record(first, 2, { ...folder, free: 0 }))).toBe(-12 * GiB);
    expect(freeChange(record(first, 2, { ...folder, free: null }))).toBeNull();
    expect(freeChange(record(first, 1, folder))).toBeNull();
    expect(record([...first, ...first, ...first, ...first, ...first], 10, folder)).toHaveLength(5);
  });

  it('flags file and name limits independently of free space', () => {
    expect(fat32Limit(4 * GiB - 1)).toBe(false);
    expect(fat32Limit(4 * GiB)).toBe(true);
    expect(fat32Limit(5 * GiB)).toBe(true);
    expect(fat32Limit(2 ** 53)).toBeNull();
    for (const name of ['COM1.txt', 'LPT²', 'x/', 'x\\y', 'a.', 'a ', 'a*', 'a'.repeat(256)]) {
      expect(windowsNameIssue(name)).toBeTruthy();
    }
    expect(windowsNameIssue('contacts.pdf')).toBeNull();
  });

  it('sorts and filters top-level entries without counting folders as oversized files', async () => {
    const panel = mount(StoragePanel, { props: { context: context() } });
    await panel.get('[data-testid=sc-space-tools]').trigger('click');
    await panel.get('[data-testid=sc-task-large]').trigger('click');
    expect(panel.text()).toContain('Count it once');
    expect(panel.text()).toContain('Partial review');
    expect(panel.get('tbody tr').text()).toContain('Projects');
    const header = panel.get('th[aria-sort]');
    await header.get('button').trigger('click');
    expect(header.attributes('aria-sort')).toBe('ascending');
    expect(panel.get('tbody tr').text()).toContain('movie');
    await panel.get('select').setValue('folders');
    expect(panel.findAll('tbody tr')).toHaveLength(1);
    await panel.get('input[type="search"]').setValue('missing');
    expect(panel.text()).toContain('No entries match');
    await panel.get('[data-testid=sc-task-back]').trigger('click');
    await panel.get('[data-testid=sc-task-drive]').trigger('click');
    expect(panel.text()).toContain('2 top-level files over the FAT32 limit');
    await panel.get('input[type="text"]').setValue('NUL.txt');
    expect(panel.text()).toContain('Windows reserves');
    await panel.get('[data-testid="sc-job-readiness"]').trigger('click');
    expect(panel.emitted('request')).toEqual([[{ type: 'navigate', section: 'maintenance' }]]);
    panel.unmount();
  });

  it('hides the drive map while a storage task is open', async () => {
    const panel = mount(StoragePanel, { props: { context: context() }, attachTo: document.body });
    const map = panel.get('[data-testid=sc-drive-map]');
    expect(map.isVisible()).toBe(true);
    await panel.findComponent({ name: 'DriveMap' }).vm.$emit('task', 'large');
    await panel.vm.$nextTick();
    expect(map.isVisible()).toBe(false);
    panel.unmount();
  });

  it('keeps previous readings separate from an interrupted or disconnected selection, and clears on scope changes', async () => {
    const panel = mount(StoragePanel, { props: { context: context() } });
    await panel.get('[data-testid=sc-space-tools]').trigger('click');
    await panel.get('[data-testid=sc-task-growth]').trigger('click');
    await panel.setProps({ context: context({ ...folder, samePool: false, free: folder.free! + 2000 }, 2) });
    expect(panel.text()).toContain('2 KB more available');
    expect(panel.text()).toContain('separate storage pool');
    await panel.setProps({ context: { ...context(), snapshot: null, error: 'Review stopped' } });
    expect(panel.find('table').exists()).toBe(false);
    expect(panel.text()).toContain('No current folder reading');
    expect(panel.text()).not.toContain('more available');
    expect(panel.findAll('.care-list li')).toHaveLength(2);
    await panel.setProps({
      context: { ...context({ ...folder, samePool: null }, 3), folder: { grant: 'b', name: 'Selection' } },
    });
    expect(panel.findAll('.care-list li')).toHaveLength(1);
    expect(panel.text()).toContain('may share space');
    await panel.setProps({ context: { ...context(), folder: null } });
    expect(panel.find('table').exists()).toBe(false);
    expect(panel.text()).not.toContain('Recent readings');
    panel.unmount();
  });
});

const complete = {
  ...folder,
  skipped: 0,
  linked: 0,
  truncated: false,
  logical: 40,
  rows: [
    { ...folder.rows[0]!, name: 'movie', logical: 10 },
    { ...folder.rows[1]!, name: 'Projects', logical: 30, skipped: 0 },
  ],
};
const changed = {
  ...complete,
  logical: 58,
  rows: [
    { ...complete.rows[0]!, name: 'import', logical: 20 },
    { ...complete.rows[1]!, logical: 38 },
  ],
};

describe('Storage growth', () => {
  it('distinguishes changing names from size changes and refuses unreliable comparisons', () => {
    const start = comparisonPoint(1, complete);
    expect(growth(start, comparisonPoint(2, changed))).toEqual({
      total: 18,
      changes: [
        { name: 'import', label: 'New name', bytes: 20 },
        { name: 'movie', label: 'Name no longer seen', bytes: -10 },
        { name: 'Projects', label: 'Size changed', bytes: 8 },
      ],
    });
    expect(growth(start, comparisonPoint(2, folder))).toBeNull();
    expect(growth(start, start)).toBeNull();
    expect(growth(start, comparisonPoint(2, { ...changed, linked: 1 }))).toEqual({ total: 18, changes: null });
    expect(growth(start, comparisonPoint(2, { ...changed, rows: [changed.rows[0]!, changed.rows[0]!] }))?.changes).toBeNull();
  });

  it('keeps names only when requested and drops the comparison on a change of depth or grant', async () => {
    const panel = mount(StoragePanel, { props: { context: context(complete) } });
    await panel.get('[data-testid=sc-space-tools]').trigger('click');
    await panel.get('[data-testid=sc-task-growth]').trigger('click');
    const card = panel.get('[data-testid="sc-growth"]');
    const capture = () => card.get('[data-testid="sc-baseline"]').trigger('click');
    await capture();
    await panel.setProps({ context: context(changed, 2) });
    expect(card.text()).toContain('18 B more');
    expect(card.text()).toContain('movie');
    await panel.setProps({ context: { ...context(changed, 3), recursive: true } });
    expect(card.text()).not.toContain('movie');
    expect(card.text()).toContain('Save comparison point');
    await capture();
    await panel.setProps({ context: { ...context(complete, 4), recursive: true, folder: { grant: 'b', name: 'folder' } } });
    expect(card.text()).not.toContain('import');
    expect(card.text()).toContain('Save comparison point');
    expect(read).not.toHaveBeenCalled();
    panel.unmount();
  });
});

const matches: CareDuplicates = {
  files: 4,
  checked: 2,
  empty: 0,
  skipped: 1,
  linked: 0,
  truncated: false,
  groups: 1,
  exact: [
    {
      count: 2,
      bytes: 10,
      members: [
        { name: 'first', folder: null },
        { name: 'second', folder: 'Archive' },
      ],
    },
  ],
  compared: 2,
  photoSkipped: 0,
  videos: 0,
  videoSkipped: 0,
  similar: [
    [0, 9].map((difference) => ({
      file: { name: 'pic' + difference + '.png', folder: null },
      shapes: difference === 9,
      bytes: 10 + difference,
      width: 64,
      height: 64,
      dataUrl: 'data:image/png;base64,AAAA',
      difference,
    })),
  ],
};

describe('Storage content checks', () => {
  it('requires an explicit comparison and keeps approximate previews separate from exact results and cleanup', async () => {
    read.mockResolvedValue(matches);
    const panel = mount(StoragePanel, { props: { context: { ...context(), recursive: true } } });
    expect(panel.find('[data-testid=sc-duplicates]').exists()).toBe(false);
    await panel.get('[data-testid=sc-space-tools]').trigger('click');
    await panel.get('[data-testid=sc-task-copies]').trigger('click');
    const card = panel.get('[data-testid="sc-duplicates"]');
    await card.get('[data-testid="sc-photos"]').setValue(true);
    expect(read).not.toHaveBeenCalled();
    await card.get('[data-testid="sc-compare"]').trigger('click');
    await flushPromises();
    expect(read).toHaveBeenCalledWith('careDuplicates', { id: expect.any(String), grant: 'a', recursive: true, photos: true });
    expect(card.text()).toContain('Partial comparison');
    expect(card.text()).toContain('1 exact content match');
    expect(card.text()).toContain('Archive');
    expect(card.findAll('.blurred img')).toHaveLength(2);
    await card.get('input[type="range"]').setValue(8);
    expect(card.findAll('img')).toHaveLength(0);
    expect(card.text()).toContain('No similar previews');
    await card.get('[data-testid="sc-copy-cleanup"]').trigger('click');
    expect(panel.emitted('request')).toEqual([[{ type: 'navigate', section: 'cleanup' }]]);
    expect(read).toHaveBeenCalledOnce();
    await panel.setProps({ context: { ...context(), recursive: true, visible: false } });
    expect(card.text()).not.toContain('Archive');
    panel.unmount();
  });

  it('cancels the right request and ignores late replies on stop, refresh or leaving the task', async () => {
    const panel = mount(StoragePanel, { props: { context: context() } });
    await panel.get('[data-testid=sc-space-tools]').trigger('click');
    await panel.get('[data-testid=sc-task-copies]').trigger('click');
    for (const reason of ['stop', 'refresh', 'back']) {
      await panel.setProps({ context: context() });
      let finish!: (result: CareDuplicates) => void;
      read.mockResolvedValue(null).mockReturnValueOnce(
        new Promise<CareDuplicates>((resolve) => {
          finish = resolve;
        }),
      );
      await panel.get('[data-testid="sc-compare"]').trigger('click');
      const [command, args] = read.mock.calls.at(-1)!;
      expect(command).toBe('careDuplicates');
      expect(args).toEqual({ id: expect.any(String), grant: 'a', recursive: false, photos: false });
      if (reason === 'stop') await panel.get('[data-testid="sc-stop-duplicates"]').trigger('click');
      else if (reason === 'back') await panel.get('[data-testid=sc-task-back]').trigger('click');
      else await panel.setProps({ context: context(folder, 2) });
      expect(read).toHaveBeenLastCalledWith('cancelSystemCare', { id: args.id });
      finish(matches);
      await flushPromises();
      expect(panel.text()).not.toContain('Archive');
    }
    panel.unmount();
  });

  it('goes on with the next part of a large library and keeps the last one when that is stopped', async () => {
    const panel = mount(DuplicateReview, { props: { context: context() } });
    read.mockResolvedValueOnce({ ...matches, next: 5000 });
    await panel.get('[data-testid="sc-compare"]').trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('Part 1');
    read.mockResolvedValue(null).mockReturnValueOnce(new Promise(() => {}));
    await panel.get('[data-testid="sc-next-part"]').trigger('click');
    expect(read).toHaveBeenLastCalledWith('careDuplicates', {
      id: expect.any(String),
      grant: 'a',
      recursive: false,
      photos: false,
      from: 5000,
    });
    await panel.get('[data-testid="sc-stop-duplicates"]').trigger('click');
    expect(panel.text()).toContain('Archive');
    expect(panel.text()).toContain('Part 1');
    read.mockResolvedValueOnce({ ...matches, groups: 0, exact: [] });
    // Moving these copies reads the folder again. The list is old then, but the way to the next part stays.
    await panel.setProps({ context: context(folder, 2) });
    expect(panel.text()).not.toContain('Archive');
    await panel.get('[data-testid="sc-next-part"]').trigger('click');
    await flushPromises();
    expect(read).toHaveBeenLastCalledWith('careDuplicates', expect.objectContaining({ from: 5000 }));
    expect(panel.text()).toContain('Part 2 · No exact matches');
    expect(panel.text()).not.toContain('Archive');
    expect(panel.find('[data-testid="sc-next-part"]').exists()).toBe(false);
    panel.unmount();
  });

  it('finishes a comparison while another tab is in front and keeps the result, the choice and covered pictures', async () => {
    const shown = { ...context(), recursive: true };
    const hidden = { ...shown, visible: false };
    const panel = mount(DuplicateReview, { props: { context: shown } });
    await panel.get('[data-testid="sc-photos"]').setValue(true);
    let finish!: (result: CareDuplicates) => void;
    read.mockResolvedValue(null).mockReturnValueOnce(new Promise<CareDuplicates>((resolve) => (finish = resolve)));
    await panel.get('[data-testid="sc-compare"]').trigger('click');
    await panel.setProps({ context: hidden });
    finish(matches);
    await flushPromises();
    expect(read).toHaveBeenCalledOnce();
    expect(panel.text()).not.toContain('Archive');
    await panel.setProps({ context: shown });
    expect(panel.text()).toContain('Archive');
    await panel.get('input[type="range"]').setValue(9);
    await panel
      .findAll('label')
      .find((label) => label.text() === 'Blur previews')!
      .get('input')
      .setValue(false);
    await panel.setProps({ context: hidden });
    await panel.setProps({ context: shown });
    expect(panel.findAll('.blurred img')).toHaveLength(2);
    expect(panel.get<HTMLInputElement>('input[type="range"]').element.value).toBe('9');
    // A reading of the folder replaces the files that the result speaks about.
    await panel.setProps({ context: { ...shown, revision: 2 } });
    expect(panel.text()).not.toContain('Archive');
    panel.unmount();
  });

  it('says that a comparison waits and keeps one of the allowed folders until access is withdrawn', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    const before = settings.careFolderChoice;
    settings.careFolderChoice = true;
    const panel = mount(DuplicateReview, { props: { context: { ...context(), folder: null } } });
    try {
      let waiting = true;
      let finish!: (result: CareDuplicates) => void;
      read.mockImplementation(async (name: string) =>
        name === 'careHomeDuplicates'
          ? new Promise((resolve) => (finish = resolve))
          : name === 'careScanProgress'
            ? { files: 0, directories: 0, skipped: 0, logical: 0, paused: false, ...(waiting ? { waiting } : {}) }
            : null,
      );
      const asked = () => read.mock.calls.filter(([name]) => name === 'careScanProgress').length;
      await panel.get('[data-testid="sc-compare-home"]').trigger('click');
      await vi.advanceTimersByTimeAsync(450);
      expect(panel.text()).toContain('Waiting for other checks to finish');
      waiting = false;
      await vi.advanceTimersByTimeAsync(500);
      expect(panel.text()).toContain('Comparing files locally');
      const count = asked();
      await vi.advanceTimersByTimeAsync(5000);
      expect(asked()).toBe(count);
      // Refreshing the overview says nothing about these folders.
      await panel.setProps({ context: { ...context(), folder: null, revision: 2 } });
      finish(matches);
      await vi.advanceTimersByTimeAsync(0);
      expect(panel.text()).toContain('Archive');
      settings.careFolderChoice = false;
      await vi.advanceTimersByTimeAsync(0);
      expect(panel.text()).not.toContain('Archive');
    } finally {
      panel.unmount();
      settings.careFolderChoice = before;
      vi.useRealTimers();
    }
  });

  it('does not disclose a failure path or start when hidden', async () => {
    read.mockRejectedValue(new Error('/private/inaccessible'));
    const panel = mount(StoragePanel, { props: { context: { ...context(), visible: false } } });
    await panel.get('[data-testid=sc-space-tools]').trigger('click');
    await panel.get('[data-testid=sc-task-copies]').trigger('click');
    await panel.get('[data-testid="sc-compare"]').trigger('click');
    expect(read).not.toHaveBeenCalled();
    await panel.setProps({ context: context() });
    await panel.get('[data-testid="sc-compare"]').trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('Could not compare this folder');
    expect(panel.text()).not.toContain('inaccessible');
    panel.unmount();
  });
});
