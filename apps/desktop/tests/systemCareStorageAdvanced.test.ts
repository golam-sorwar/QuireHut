import { mount, flushPromises } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import { historyBars, storageMap } from '@/lib/system-care/storage/analytics';
import PhotoCompare from '@/components/system-care/storage/PhotoCompare.vue';
import FolderMap from '@/components/system-care/storage/FolderMap.vue';
import SavedReadings from '@/components/system-care/storage/SavedReadings.vue';
import { settings } from '@/lib/store';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));

const rows = [50, 34, 2].map((logical) => ({
  logical,
  name: 'Same name',
  directory: false,
  allocated: null,
  files: 1,
  skipped: 0,
}));
it('maps area in proportion to measured bytes including bytes outside the visible entries', async () => {
  const tiles = storageMap(rows, 100);
  expect(tiles.map((t) => t.size)).toEqual([50, 34, 16]);
  expect(tiles[2]?.row).toBeNull();
  for (const tile of tiles) expect((tile.width * tile.height) / 100).toBeCloseTo(tile.size);
  expect(storageMap(rows, 10)).toEqual([]);
  expect(storageMap([], 0)).toEqual([]);
  const wrapper = mount(FolderMap, { props: { rows, total: 100 } });
  await wrapper.get('button[aria-label*="34%"]').trigger('click');
  await wrapper.get('.readout button').trigger('click');
  expect(wrapper.emitted('show')).toEqual([[rows[1]]]);
  wrapper.unmount();
});

it('does not present a partial, missing or out-of-order measurement as a change', () => {
  const history = [
    { logical: 23, free: 400, at: 3, partial: false },
    { logical: 8, free: 300, at: 2, partial: true },
    { logical: 20, free: null, at: 1, partial: false },
  ];
  expect(historyBars(history, 'logical').map((r) => r.change)).toEqual([null, null, null]);
  expect(historyBars(history, 'free').map((r) => r.change)).toEqual([null, null, 100]);
  expect(historyBars(history.reverse(), 'free').every((r) => r.change === null)).toBe(true);
});

it('saves only manually selected totals and allows removal after reopening', async () => {
  settings.careReadings = [];
  const current = { at: 100, free: 23, logical: 120, recursive: true, files: 3 };
  read.mockResolvedValue(undefined);
  const panel = mount(SavedReadings, { props: { current, enabled: true } });
  expect(settings.careReadings).toEqual([]);
  await panel.get('[data-testid=sc-save-totals]').trigger('click');
  await flushPromises();
  expect(settings.careReadings).toEqual([current]);
  expect(panel.get('[data-testid=sc-save-totals]').attributes('disabled')).toBeDefined();
  panel.unmount();
  const again = mount(SavedReadings, { props: { current: null, enabled: true } });
  expect(again.text()).toContain('120 B in files');
  await again.get('button[aria-label^="Remove reading"]').trigger('click');
  await flushPromises();
  expect(settings.careReadings).toEqual([]);
  again.unmount();
});

it('confirms a saved reading across field order changes but reports a changed total', async () => {
  const current = { at: 100, free: 23, logical: 120, recursive: true, files: 3 };
  for (const files of [3, 4]) {
    settings.careReadings = [];
    read.mockImplementationOnce(async () => {
      settings.careReadings = [{ at: 100, logical: 120, free: 23, files, recursive: true }];
    });
    const panel = mount(SavedReadings, { props: { current, enabled: true } });
    await panel.get('[data-testid=sc-save-totals]').trigger('click');
    await flushPromises();
    expect(panel.text()).toContain(files === 3 ? 'Reading saved on this device.' : 'Could not confirm the change.');
    panel.unmount();
  }
  settings.careReadings = [];
});

it('magnifies the same preview region on both sides and changes only the chosen comparison', async () => {
  const group = [0, 5, 8].map((difference) => ({
    file: { folder: null, name: 'Photo ' + difference },
    dataUrl: 'data:image/png;base64,AAAA',
    bytes: 10,
    width: 20,
    height: 30,
    difference,
    shapes: false,
  }));
  const panel = mount(PhotoCompare, { props: { group } });
  await panel.get('select').setValue('2');
  expect(panel.text()).toContain('Photo 8');
  await panel.get('.controls input').setValue('3');
  for (const image of panel.findAll<HTMLImageElement>('img')) expect(image.element.style.transform).toBe('scale(3)');
  expect(panel.get('img[alt^=Right]').attributes('alt')).toContain('Photo 8');
  await panel.get('button').trigger('click');
  expect(panel.findAll('.controls input')).toHaveLength(1);
  panel.unmount();
});
