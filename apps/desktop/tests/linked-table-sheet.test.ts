import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { shallowRef } from 'vue';
import SheetRefresh from '@/components/linked/SheetRefresh.vue';
import { MASKED_SECRET } from '@/lib/devtools';
import { arrivals, arrive, waiting } from '@/lib/sendTo/route';
import {
  arrange,
  blockFor,
  editsFor,
  entered,
  markOf,
  meant,
  readLinks,
  valuesOf,
  shownDifference,
  type SheetValue,
} from '@/lib/sendTo/sheetRefresh';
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
    grid[row - 1]![column - 1] =
      kind === 'date'
        ? ['date', value!, null, value!]
        : [kind === 'number' ? 'number' : 'text', kind === 'clear' ? '' : value!, null];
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

const day = (raw: string, text: string): SheetValue => ['date', raw, null, text];
it('keeps days as days and long decimals as numbers in a refresh and on the way back', async () => {
  grid = [
    [cell('ID'), cell('Day'), cell('Sum')],
    [cell('0004'), day('45296', '2024-01-05'), cell('4.5999999999999996', 'number')],
    [cell('0005'), day('45296.4375', '2024-01-05T10:30:00'), cell('1234567.8900000001', 'number')],
    // A time alone is no day. It stays the number that it is.
    [cell('0006'), day('0.5', ''), cell('1e-7', 'number')],
  ];
  await open();
  await send(
    [
      ['ID', 'Day', 'Sum'],
      ['0004', '2024-02-01', '5'],
      ['0005', '2024-02-02 08:15', '6'],
      ['0006', '0.5', '4.6000000000000001'],
    ],
    [
      ['string', 'string', 'number'],
      ['string', 'string', 'number'],
      ['string', 'number', 'number'],
    ],
  );
  await click('Apply');
  const kinds = () => grid.slice(1).map((row) => row.map(([kind, raw]) => `${kind} ${raw}`));
  expect(kinds()).toEqual([
    ['text 0004', 'date 2024-02-01', 'number 5'],
    ['text 0005', 'date 2024-02-02T08:15:00', 'number 6'],
    ['text 0006', 'date 0.5', 'number 4.6'],
  ]);
  await click('Compare and go back');
  await click('Go back');
  expect(kinds()).toEqual([
    ['text 0004', 'date 2024-01-05', 'number 4.6'],
    ['text 0005', 'date 2024-01-05T10:30:00', 'number 1234567.89'],
    ['text 0006', 'date 0.5', 'number 1e-7'],
  ]);
});

it('reads days and amounts of a file by what the column holds', () => {
  const before = valuesOf([
    [cell('Code'), cell('Day'), cell('Cost')],
    [cell('12'), day('45296', '2024-01-05'), cell('5', 'number')],
  ]);
  const rows = [
    ['Code', 'Day', 'Cost'],
    ['2024-01-05', '2024-01-06', 'GBP 5.5'],
    ['1e5', '05/01/2024', 'GBP 4.5999999999999996'],
    ['7', '2024-01-06T10:00:00+02:00', '12345678901234567'],
  ];
  const { after, money } = arrange(before, { from: 'x', rows });
  expect(after.slice(1).map((row) => row.map((value) => meant(value)))).toEqual([
    [
      { kind: 'text', value: '2024-01-05' },
      { kind: 'date', value: '2024-01-06' },
      { kind: 'number', value: '5.5' },
    ],
    [
      { kind: 'text', value: '1e5' },
      { kind: 'text', value: '05/01/2024' },
      { kind: 'number', value: '4.6' },
    ],
    [
      { kind: 'text', value: '7' },
      { kind: 'text', value: '2024-01-06T10:00:00+02:00' },
      { kind: 'text', value: '12345678901234567' },
    ],
  ]);
  expect(money).toEqual(['Cost (GBP)']);
  rows[3]![2] = 'EUR 7';
  expect(() => arrange(before, { from: 'x', rows })).toThrow('more than one currency');
  // A cell that did not show days gets that look, and a block leaves out what it can't say.
  const at = { row: 1, column: 1 };
  const next = [['Day'], ['2024-01-06'], ['2024-01-06T10:00:00'], ['1e30']];
  const date = { format: 'date' };
  expect(editsFor([['Day'], ['2024-01-05']], next.slice(0, 3), at, (row) => row === 1)).toEqual([
    { row: 2, column: 1, kind: 'date', value: '2024-01-06' },
    { row: 3, column: 1, kind: 'date', value: '2024-01-06T10:00:00', style: date },
  ]);
  expect(blockFor(next, at, (row) => row < 2)).toEqual({
    lines: [['Day'], ['2024-01-06'], [''], ['']],
    edits: [
      { row: 3, column: 1, kind: 'date', value: '2024-01-06T10:00:00', style: date },
      { row: 4, column: 1, kind: 'number', value: '1e30' },
    ],
  });
});

it('loses no digit of a long number, no word beside one and no form of a day in a text file', () => {
  const number = (raw: string) => valuesOf([[cell(raw, 'number')]])[0]![0]!;
  expect(meant(number('4111111111111111'))).toEqual({ kind: 'text', value: '4111111111111111' });
  expect(meant(number('1000000000000000000')).kind).toBe('number');
  const before = valuesOf(
    [
      [cell('Day'), cell('Cost')],
      [cell('2024-03-15 10:30', 'date'), cell('5', 'number')],
    ],
    false,
  );
  expect(before[1]).toEqual(['2024-03-15 10:30', '5']);
  const rows = [
    ['Day', 'Cost'],
    ['2024-03-16 09:00', 'TBC 3 items'],
  ];
  const { after, money } = arrange(before, { from: 'x', rows });
  expect(after[1]).toEqual(['2024-03-16 09:00', 'TBC 3 items']);
  expect(money).toEqual([]);
  // Saving writes the same row in another way.
  const typedRow = [cell('TRUE', 'boolean'), cell('5.10', 'number')];
  expect(markOf(typedRow)).toBe(markOf([cell('1', 'boolean'), cell('5.1', 'number')]));
});

it('never goes back into other rows after rows came or went', async () => {
  await open();
  const rows = [
    ['ID', 'Name', 'Sum'],
    ['0004', 'Lamp', '42'],
    ['0005', 'Cup', '8'],
  ];
  await send(rows);
  await click('Apply');
  const changed = async (next: SheetValue[][]) => {
    change.mockClear();
    grid = next;
    await ui!.setProps({ rows: grid.length });
    await click('Compare and go back');
    expect(change).not.toHaveBeenCalled();
    return ui!.text();
  };
  const now = grid.map((row) => [...row]);
  const title = [cell('Orders'), cell(''), cell('')];
  expect(await changed([title, ...now])).toContain('not where they were');
  // Another heading in the same place.
  expect(await changed([title, ...now.slice(1)])).toContain('headings of these cells are not the ones');
  // A row in between moves the last one out of the cells.
  expect(await changed([now[0]!, now[1]!, title, now[2]!, now[3]!])).toContain('not where they were');
  // A person can say where the rows are now.
  await ui!.setProps({ address: 'A2:C5' });
  await changed([title, ...now]);
  await click('Use the selected cells, A2:C5');
  await click('Compare and go back');
  await click('Go back');
  expect(values()).toEqual([
    ['Orders', '', ''],
    ['ID', 'Name', 'Sum'],
    ['0004', 'Lamp', '23'],
    ['0005', 'Cup', '7'],
    ['', '', ''],
  ]);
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
