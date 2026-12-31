import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { beforeEach, expect, it, onTestFinished, vi } from 'vitest';
import { tableSource } from '@/lib/sendTo/linkedTable';
import { savers } from '@/lib/store';
import LinkedTable from '@/notes/links/LinkedTable.vue';
import type { Place } from '@/notes/links/place';
import WordReview from '@/words/WordReview.vue';
import WordTable from '@/words/WordTable.vue';
import { fromInput, linkOf, tableBlock } from '@/words/layout';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const old: Place = {
  name: 'May.csv',
  sheet: 'May.csv',
  cells: 'B3:C3',
  table: [['0004', '23']],
  key: '47d57217-d353-46c8-a66c-ad48a85185cb',
  id: 'a'.repeat(32),
  reading: { delimiter: ';', encoding: 'utf-8' },
};
const next = { name: 'June.csv', handle: 'chosen', revision: 'revision' };
let rows: string[][];
let pendingLink: Promise<string> | undefined;
let ui: VueWrapper;
/** Earlier values as this computer keeps them, or nothing when they can't be kept. */
let earlier: { id: string; rows: string[][] }[] | undefined;
beforeEach(() => {
  earlier = [];
  rows = [['0004', '42']];
  pendingLink = undefined;
  call.mockReset().mockImplementation(async (name, args) => {
    if (args?.kind === 'words.read') return { revision: '', comments: true, blocks: [{ text: '', locked: false }] };
    if (name === 'pickSave') return { grant: 'destination' };
    if (name === 'placeStatus') return 'found';
    if (name === 'pickFiles') return [next];
    if (name === 'openPlace') return { ...next, name: old.name };
    if (args?.kind === 'table.link') return { rows: rows.map((r) => [...r]) };
    if (name === 'linkedData') {
      if (!earlier) throw { code: 'damaged', detail: '' };
      if (args.ask.act !== 'keep') return [...earlier];
      earlier.unshift(args.ask.snapshot);
      return true;
    }
    if (name === 'linkFile') return pendingLink ?? 'b'.repeat(32);
    return { warnings: [] };
  });
});
async function click(name: string) {
  const button = ui.findAll('button').find((b) => b.text() === name || b.attributes('aria-label') === name);
  expect(button, name).toBeDefined();
  await button!.trigger('click');
  await flushPromises();
}
const global = { stubs: { teleport: true } };
async function open(linked = true) {
  ui = mount(WordReview, {
    props: { id: 'linked-test', input: { name: 'Report', rows: old.table, place: linked ? old : undefined } },
    global,
  });
  onTestFinished(() => ui.unmount());
  await flushPromises();
}
const grid = () => ui.getComponent(WordTable).props('grid');

it('changes a source and its reviewed cells as one document edit, without saving private associations', async () => {
  await open();
  await click('Change source');
  const review = ui.get('[role="dialog"]');
  expect(review.text()).toContain('May.csv');
  expect(review.text()).toContain('June.csv');
  expect(review.text()).toContain('C3');
  expect(call).not.toHaveBeenCalledWith('linkFile', expect.anything());
  expect(call).toHaveBeenCalledWith(
    'runTool',
    expect.objectContaining({
      kind: 'table.link',
      params: expect.objectContaining({ sheet: 'June.csv', column: 2, row: 3, width: 2, height: 1, options: old.reading }),
    }),
  );
  await click('Update table');
  const refreshed = { ...old, id: 'b'.repeat(32), name: next.name, sheet: next.name, table: rows };
  expect(linkOf(grid())).toEqual(refreshed);
  expect(grid().rows).toEqual(rows);
  await click('Undo');
  expect(grid().rows).toEqual(old.table);
  expect(linkOf(grid())).toEqual(old);
  await click('Redo');
  expect(grid().rows).toEqual(rows);
  expect(linkOf(grid())).toEqual(refreshed);
  expect(await savers.get('linked-test')?.()).toBe(true);
  const saved = call.mock.calls.find(([, args]) => args?.kind === 'words.save')![1].params.blocks;
  expect(saved[1].table.rows).toEqual(rows);
  expect(JSON.stringify(saved)).not.toMatch(/May\.csv|June\.csv|chosen|bbbbbbbb|47d57217/);
});

it('reviews the same text that survives document cleanup and restores the link on Undo', async () => {
  rows = [['0004', 'A\tB\r\nC']];
  await open();
  await click('Refresh');
  expect(ui.get('[role="dialog"]').text()).toContain('A B\nC');
  await click('Update table');
  expect(grid().rows).toEqual([['0004', 'A B\nC']]);
  expect(linkOf(grid())?.table).toEqual(grid().rows);
  await click('Undo');
  expect(linkOf(grid())).toEqual(old);
  await click('Redo');
  expect(linkOf(grid())?.table).toEqual(grid().rows);
  await click('Detach and edit');
  expect(linkOf(grid())).toBeUndefined();
  expect(ui.get('table').attributes('aria-label')).toContain('Spreadsheet copy');
  await click('Undo');
  expect(linkOf(grid())?.table).toEqual(grid().rows);
});

it('keeps a spreadsheet copy distinct from a hand-made table across cell edits', async () => {
  await open(false);
  const cell = ui.get('textarea[aria-label="Row 1, column 1"]');
  await cell.trigger('focus');
  await cell.setValue('local');
  expect(ui.text()).toContain('Spreadsheet copy');
  expect(ui.text()).not.toContain('Refresh');
  expect(JSON.stringify(grid())).toBe('{"header":true,"rows":[["local","23"]]}');
  const plain = mount(WordTable, {
    props: { grid: tableBlock({ header: true, rows }).table!, locked: false, disabled: false, name: 'Table', active: true },
  });
  expect(plain.text()).not.toContain('Spreadsheet copy');
  plain.unmount();
});

it('keeps separate snapshots even if a caller reuses a grid and changes the source later', () => {
  const place = { ...old, table: [['0004', '23']] };
  const initial = fromInput({ name: 'Report', place, rows: place.table })[1]!.table!;
  const other = tableBlock(initial, { ...place, id: 'other' }).table!;
  place.table[0]![1] = 'changed';
  expect(linkOf(initial)).toEqual(old);
  expect(linkOf(other)?.id).toBe('other');
});

it('discards a delayed link when Undo restores a different snapshot under the same key', async () => {
  await open();
  await click('Refresh');
  await click('Update table');
  expect(grid().rows).toEqual(rows);
  rows = [['0004', '99']];
  await click('Change source');
  let finish!: (id: string) => void;
  pendingLink = new Promise((resolve) => {
    finish = resolve;
  });
  await click('Update table');
  expect(call).toHaveBeenCalledWith('linkFile', { handle: next.handle });
  await click('Undo');
  finish('d'.repeat(32));
  await flushPromises();
  expect(ui.find('[role="dialog"]').exists()).toBe(false);
  expect(linkOf(grid())).toEqual(old);
  expect(grid().rows).toEqual(old.table);
  await click('Redo');
  expect(grid().rows).toEqual([['0004', '42']]);
});

it('keeps the original worksheet and reading settings without guessing a different layout', () => {
  const place = { ...old, name: 'May.xlsx', sheet: 'Costs', reading: undefined };
  expect(tableSource(place, 'June.xlsx')).toEqual({ ...place, name: 'June.xlsx' });
  expect(tableSource({ ...place, sheet: undefined }, 'June.xlsx')).toBeUndefined();
  expect(tableSource(old, 'June.tsv')).toBeUndefined();
  expect(tableSource(old, 'folder/June.csv')).toBeUndefined();
  expect(tableSource({ ...old, sheet: 'Other' }, 'June.csv')).toBeUndefined();
  expect(tableSource(old, 'a'.repeat(252) + '.csv')).toBeUndefined();
});

it('allows the same saved link to be read back, but withdraws review when its owner is disabled', async () => {
  const w = mount(LinkedTable, {
    props: {
      place: old,
      save: async (): Promise<boolean> => {
        await w.setProps({ place: JSON.parse(JSON.stringify(old)) });
        return true;
      },
    },
    global,
  });
  ui = w;
  onTestFinished(() => w.unmount());
  await click('Refresh');
  expect(w.find('[role="dialog"]').exists()).toBe(true);
  await w.setProps({ disabled: true });
  expect(w.find('[role="dialog"]').exists()).toBe(false);
  expect(w.emitted('apply')).toBeUndefined();
  expect(call).toHaveBeenCalledWith('forget', { handles: ['chosen'] });
});

it('preserves the table on cancel or when the reviewed source changes before confirmation', async () => {
  await open();
  rows = old.table!;
  await click('Change source');
  expect(ui.get('[role="dialog"]').text()).toContain('unchanged');
  await click('Cancel');
  expect(linkOf(grid())).toEqual(old);
  expect(call).toHaveBeenCalledWith('forget', { handles: ['chosen'] });
  await click('Change source');
  rows = [['unreviewed', '99']];
  await click('Update table');
  expect(linkOf(grid())).toEqual(old);
  expect(call).not.toHaveBeenCalledWith('linkFile', expect.anything());
  expect(ui.get('.snapshot [role="status"]').text()).toContain('changed');
});

it('keeps the values from before a refresh and goes back to them after showing the difference', async () => {
  await open();
  await click('Refresh');
  expect(earlier).toEqual([]);
  await click('Update table');
  expect(grid().rows).toEqual([['0004', '42']]);
  expect(earlier).toMatchObject([{ rows: old.table, source: { name: 'May.csv', cells: 'B3:C3' } }]);
  await click('Compare and go back');
  const review = ui.get('[role="dialog"]');
  expect(review.text()).toContain('1 cell differs');
  expect(review.text()).toContain('C3');
  expect(grid().rows).toEqual([['0004', '42']]);
  await click('Go back');
  expect(grid().rows).toEqual(old.table);
  expect(linkOf(grid())).toEqual(old);
  expect(earlier!.map((s) => s.rows)).toEqual([[['0004', '42']], old.table]);
  await click('Undo');
  expect(grid().rows).toEqual([['0004', '42']]);
});

it('changes nothing when the earlier values cannot be kept, until the person decides to go on', async () => {
  earlier = undefined;
  await open();
  await click('Refresh');
  await click('Update table');
  expect(ui.get('[role="dialog"]').text()).toContain('Nothing has changed yet');
  expect(grid().rows).toEqual(old.table);
  await click('Update without keeping them');
  expect(grid().rows).toEqual([['0004', '42']]);
});
