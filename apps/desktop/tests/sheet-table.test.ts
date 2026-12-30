import { mount } from '@vue/test-utils';
import { expect, it } from 'vitest';
import { beneath, type Area, type SheetTable, type TableLook } from '@/spreadsheet/aside';
import { drawn } from '@/spreadsheet/highlight';
import TablePanel from '@/spreadsheet/TablePanel.vue';

const table = (more: Partial<SheetTable> = {}): SheetTable => ({
  name: 'Sales',
  area: [2, 1, 6, 3],
  headings: true,
  totals: false,
  columns: ['Name', 'Region', 'Total'],
  look: 'TableStyleMedium2',
  bands: true,
  first: false,
  last: false,
  linked: false,
  slicers: false,
  ...more,
});
const looks: TableLook[] = Array.from({ length: 28 }, (_, i) => ({ name: 'L' + i, head: {}, bands: [{}, {}] }));
const panel = (area: Area, list: SheetTable[] = []) =>
  mount(TablePanel, { props: { address: 'A1', area, busy: false, tables: { list, looks }, types: () => [] } });

it('puts the colours of a table under those of the cell', () => {
  const head = { fill: '#112233', colour: '#ffffff', bold: true };
  expect(beneath(drawn({}), head)).toMatchObject(head);
  expect(beneath(drawn({ colour: '#000000' }), head).colour).toBe('#ffffff');
  expect(beneath(drawn({}, { colour: '#000000' }), head, '#000000').colour).toBe('#000000');
  // White letters on the own yellow of a cell could not be read.
  expect(beneath(drawn({ fill: '#ffff00' }), head)).toMatchObject({ fill: '#ffff00', colour: undefined });
  expect(beneath(drawn({}), undefined)).toEqual(drawn({}));
});
it('makes a table with a name and a look', async () => {
  const p = panel([1, 1, 4, 2]);
  await p.get('[aria-label="Dark 1"]').trigger('click');
  await p.get('input.input').setValue(' Orders ');
  await p.get('form').trigger('submit');
  expect(p.emitted('make')).toEqual([[{ look: 'L21', name: 'Orders' }]]);
  expect(p.text()).not.toContain('Make ordinary cells');
});
it('changes the table that has the selected cell', async () => {
  const p = panel([3, 2, 3, 2], [table()]);
  expect(p.get('legend').text()).toBe('A2:C6');
  await p.get('[aria-label="Light 2"]').trigger('click');
  await p.get('input[type=checkbox]').setValue(false);
  await p.get('[aria-label="Filter by Region"]').trigger('click');
  expect(p.emitted('change')).toEqual([
    ['Sales', { wish: { look: 'L1' } }],
    ['Sales', { wish: { bands: false } }],
  ]);
  expect(p.emitted('filter')).toEqual([[table(), 1]]);
});
it('takes a new size only from the heading row down', async () => {
  const button = (area: Area, more = {}) =>
    panel(area, [table(more)])
      .findAll('button')
      .find((b) => /Change to|Use the selected/.test(b.text()));
  expect(button([3, 1, 9, 3])!.attributes('disabled')).toBeDefined();
  expect(button([2, 1, 6, 3])!.attributes('disabled')).toBeDefined();
  expect(button([2, 1, 9, 4])!.text()).toBe('Change to A2:D9');
  expect(button([2, 1, 9, 4], { totals: true })).toBeUndefined();
});
it('says that slicers of Excel and a link to a source go with their table', () => {
  const said = (more = {}) =>
    panel([3, 2, 3, 2], [table(more)])
      .findAll('.hint')
      .at(-1)!
      .text();
  expect(said()).toBe('Contents and own formats stay. The colours of the table go.');
  expect(said({ slicers: true })).toBe(
    'Contents and own formats stay. The colours of the table go, and so do its slicers from Excel.',
  );
  expect(said({ linked: true })).toBe(
    'Contents and own formats stay. The colours of the table go. The link to its source goes too, so Excel no longer refreshes the cells.',
  );
});
