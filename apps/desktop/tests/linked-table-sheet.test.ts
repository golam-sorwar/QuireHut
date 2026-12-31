import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { shallowRef } from 'vue';
import SheetRefresh from '@/components/linked/SheetRefresh.vue';
import { MASKED_SECRET } from '@/lib/devtools';
import { arrivals, arrive, waiting } from '@/lib/sendTo/route';
import { arrange, entered, readLinks, shownDifference, type SheetValue } from '@/lib/sendTo/sheetRefresh';
import { activeId, tabs } from '@/lib/store';
import type { Edit } from '@/spreadsheet/edit';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
let grid: SheetValue[][];
let earlier: { id: string; taken: number; source: { name: string }; rows: string[][] }[];
let ui: VueWrapper | undefined;
const cell = (raw: string, kind = 'text'): SheetValue => [kind, raw, null];
const change = vi.fn(async (edits: Edit[]) => {
  for (const { row, column, kind, value } of edits)
    grid[row - 1]![column - 1] = [kind === 'number' ? 'number' : 'text', kind === 'clear' ? '' : value!, null];
  return true;
});
const paste = vi.fn(async () => true);
beforeEach(() => {
  grid = [
    [cell('ID'), cell('Name'), cell('Sum')],
    [cell('0004'), cell('Lamp'), cell('23', 'number')],
    [cell('0005'), cell('Cup'), cell('7', 'number')],
    [cell(''), cell(''), cell('')],
  ];
  earlier = [];
  call.mockReset().mockImplementation(async (name, args) => {
    if (name !== 'linkedData') throw Error('Nothing else is asked for: ' + name);
    if (args.ask.act === 'keep') earlier.unshift(args.ask.snapshot);
    return args.ask.act === 'keep' ? true : [...earlier];
  });
  tabs.push({ id: 'sheet', kind: 'tool', title: 'Orders.xlsx', tool: 'data-studio', files: [] });
  activeId.value = 'sheet';
});
afterEach(() => {
  ui?.unmount();
  tabs.splice(1);
  activeId.value = 'home';
  arrivals.clear();
  waiting.value = undefined;
  change.mockClear();
  paste.mockClear();
});
async function open(props: object = {}) {
  const data = shallowRef<Record<string, unknown>>({});
  const kept = { data, set: async (key: string, value: unknown) => void (data.value = { ...data.value, [key]: value }) };
  ui = mount(SheetRefresh, {
    props: {
      tab: 'sheet',
      file: { name: 'Orders.xlsx', handle: 'h', revision: 'r', bytes: 1, info: null, error: null },
      sheet: 'Orders',
      address: 'A1',
      rows: grid.length,
      columns: [1, 2, 3],
      filtered: false,
      excel: true,
      revision: 1,
      busy: false,
      kept: kept as never,
      position: async (row: number) => row,
      read: async (row: number, column: number, rows: number, columns: number) =>
        grid.slice(row - 1, row - 1 + rows).map((line) => line.slice(column - 1, column - 1 + columns)),
      change,
      paste,
      ...props,
    },
  });
  await flushPromises();
  return data;
}
async function send(rows: string[][], kinds?: string[][]) {
  arrive('sheet', { from: 'API response', rows, kinds });
  await flushPromises();
}
async function click(name: string) {
  const button = ui!.findAll('button').find((b) => b.text() === name);
  expect(button, name).toBeDefined();
  await button!.trigger('click');
  await flushPromises();
}
const values = () => grid.map((row) => row.map(([, raw]) => raw));

it('shows what differs, keeps the values from before, applies them as one change and goes back', async () => {
  const data = await open();
  const before = values();
  // The columns come in another order, and one that the sheet does not have is named and left out.
  await send([
    ['Sum', 'ID', 'Name', 'Note'],
    ['42', '0004', 'Lamp', 'x'],
    ['7', '0005', 'Mug', 'y'],
    ['1', '0006', 'Pen', 'z'],
  ]);
  expect(ui!.text()).toContain('5 cells differ · 1 row more');
  expect(ui!.text()).toContain('left out: Note');
  expect(change).not.toHaveBeenCalled();
  expect(values()).toEqual(before);
  expect(earlier).toEqual([]);
  await click('Apply');
  expect(change).toHaveBeenCalledTimes(1);
  expect(grid[1]).toEqual([cell('0004'), cell('Lamp'), cell('42', 'number')]);
  expect(grid[3]).toEqual([cell('0006'), cell('Pen'), cell('1', 'number')]);
  expect(earlier[0]!.rows).toEqual([
    ['ID', 'Name', 'Sum'],
    ['0004', 'Lamp', '23'],
    ['0005', 'Cup', '7'],
  ]);
  expect(readLinks(data.value.linked).Orders).toMatchObject({ cells: 'A1:C4' });
  await click('Compare and go back');
  expect(ui!.text()).toContain('1 row fewer');
  expect(values()[1]![2]).toBe('42');
  await click('Go back');
  expect(values()).toEqual(before);
  expect(grid[1]![2]![0]).toBe('number');
  // Nothing was sent anywhere: only this computer was asked to keep and list values.
  expect(new Set(call.mock.calls.map(([name]) => name))).toEqual(new Set(['linkedData']));
});

it('leaves the sheet as it is when the rows do not fit it', async () => {
  await open();
  const before = values();
  await send([
    ['ID', 'Name'],
    ['1', 'x'],
  ]);
  expect(ui!.text()).toContain('no column called Sum');
  await send([['ID', 'ID', 'Name', 'Sum']]);
  expect(ui!.text()).toContain('no heading twice');
  grid.push([cell('Total'), cell(''), cell('30', 'number')]);
  await ui!.setProps({ rows: grid.length, address: 'A1:C3' });
  await send([['ID', 'Name', 'Sum'], ...['1', '2', '3', '4', '5'].map((id) => [id, 'x', id])]);
  expect(ui!.text()).toContain('other cells below');
  grid[2]![2] = ['number', '7', 'SUM(1,6)'];
  await send([['ID', 'Name', 'Sum']]);
  expect(ui!.text()).toContain('These cells have formulas');
  grid[2]![2] = cell('7', 'number');
  grid.pop();
  expect(values()).toEqual(before);
  expect(change).not.toHaveBeenCalled();
  expect(earlier).toEqual([]);
});

it('compares again when the sheet changed during the review', async () => {
  await open();
  await send([
    ['ID', 'Name', 'Sum'],
    ['0004', 'Lamp', '42'],
  ]);
  grid[1]![1] = cell('Lantern');
  await click('Apply');
  expect(ui!.text()).toContain('changed during the review');
  expect(change).not.toHaveBeenCalled();
});

it('adds rows after the last one only in an Excel file, with codes and texts still as text', async () => {
  grid.pop();
  await open();
  const rows = [
    ['ID', 'Name', 'Sum'],
    ['0004', 'Lamp', '23'],
    ['0005', '=1+1', '7'],
    ['12', 'Pen', '1'],
  ];
  await send(rows);
  await click('Apply');
  expect(change).not.toHaveBeenCalled();
  expect(paste).toHaveBeenCalledWith(1, 1, "ID\tName\tSum\n0004\tLamp\t23\n0005\t'=1+1\t7\n'12\tPen\t1");
  await ui!.setProps({ excel: false });
  await send(rows);
  expect(ui!.text()).toContain('Save the sheet as an Excel copy');
});

it('never shows a secret or replaces one by its cover', () => {
  const before = [
    ['ID', 'api_key'],
    ['1', 'synthetic-before'],
  ];
  const arrival = {
    from: 'x',
    rows: [
      ['ID', 'api_key'],
      ['1', MASKED_SECRET],
    ],
  };
  expect(() => arrange(before, arrival)).toThrow('covered in api_key');
  const shown = JSON.stringify(shownDifference(before, [before[0]!, ['1', 'synthetic-after']]));
  expect(shown).not.toContain('synthetic');
  expect(shown).toContain('••••');
  expect(['12', '=A1', "'x", 'TRUE', 'plain'].map((text) => entered('text', text))).toEqual([
    "'12",
    "'=A1",
    "''x",
    "'TRUE",
    'plain',
  ]);
});

it('ignores kept links that do not look like one', () => {
  expect(readLinks(null)).toEqual({});
  const good = { key: 'k', cells: 'A1:B2', request: { id: 'i', name: 'Shop.api.json', request: 2, title: '2 · GET List' } };
  expect(readLinks({ a: good, b: null, c: { key: 1 }, d: { ...good, request: { id: 'i' } } })).toEqual({
    a: good,
    d: { key: 'k', cells: 'A1:B2' },
  });
});
