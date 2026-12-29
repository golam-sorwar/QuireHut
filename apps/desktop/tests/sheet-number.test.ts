import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import NumberPanel from '@/spreadsheet/NumberPanel.vue';
import NumberTile from '@/spreadsheet/NumberTile.vue';
import SummaryChart from '@/spreadsheet/SummaryChart.vue';
import SummaryPanel from '@/spreadsheet/SummaryPanel.vue';
import { asCells, changed, changeWords, large, valueOf, type Found } from '@/spreadsheet/bigNumber';

const cells = (sum: number, count = 3): Found => ({
  count,
  numbers: count,
  dates: false,
  text: 'x',
  sum,
  average: sum / count,
  smallest: 1,
  largest: 9,
});
it('compares two numbers without dividing by nothing', () => {
  expect(changeWords(changed(150, 120)!)).toBe('+30 (+25%)');
  expect(changeWords(changed(-150, -120)!)).toBe('-30 (-25%)');
  expect(changeWords(changed(5, 0)!)).toBe('+5');
  expect(changed(5, null)).toBeUndefined();
});
it('adds up no days and takes one cell only alone', () => {
  const days = { ...cells(90000), dates: true };
  expect([valueOf(days, 'sum'), valueOf(days, 'largest'), valueOf(days, 'count')]).toEqual([null, 9, 3]);
  expect([valueOf(cells(4), 'cell'), valueOf(cells(4, 1), 'cell')]).toEqual([null, 4]);
});
it('shortens only a number that does not fit', () => {
  expect(large(1284.5)).toBe('1,284.5');
  expect(large(1_234_567_890_123)).toBe('1.2T');
});
it('writes live formulas and guards the one that divides', () => {
  const area: [number, number, number, number] = [2, 2, 9, 2];
  const plain = asCells({ how: 'sum', name: '=Sales', area, value: 5, date: false }, 1, 4);
  expect(plain.text).toEqual([
    ['Sales', ''],
    ['=SUM($B$2:$B$9)', ''],
  ]);
  const other = { name: 'Last year', area: [2, 3, 9, 3] as typeof area, value: 4 };
  const both = asCells({ how: 'average', name: 'Mean', area, value: 5, date: false, other }, 1, 4);
  expect(both.text[2]).toEqual([
    '=D2-AVERAGE($C$2:$C$9)',
    '=IF(AVERAGE($C$2:$C$9)=0,"",(D2-AVERAGE($C$2:$C$9))/ABS(AVERAGE($C$2:$C$9)))',
  ]);
  expect(both.text[3]![0]).toBe('Compared with Last year');
});
it('says the whole number and the comparison to a screen reader', () => {
  const w = mount(NumberTile, { props: { name: 'Sales', value: 1234567.125, other: { name: 'Last year', value: 1234567.125 } } });
  expect(w.get('title').text()).toBe('Sales: 1,234,567.125. 0 (0%) compared with Last year');
  w.unmount();
});
it('puts the number beside the table, and nowhere that is not free', async () => {
  let taken = false;
  const read = vi.fn(async (areas: unknown[], place?: unknown) => ({
    figures: areas.map((_, i) => cells(i ? 120 : 150)),
    free: [1, 5] as [number, number],
    ...(place ? { taken } : {}),
  }));
  const w = mount(NumberPanel, { props: { address: 'B2:B9', scope: 1, busy: false, read } });
  await flushPromises();
  expect(w.get('.tile svg').text()).toContain('150');
  await w.get('input[type=checkbox]').setValue(true);
  await w.get('[aria-label="Cells to compare with"]').setValue('C2:C9');
  await flushPromises();
  expect(w.get('.tile svg').text()).toContain('+30 (+25%)');
  taken = true;
  await w.get('button.primary').trigger('click');
  await flushPromises();
  expect(w.emitted('put')).toBeUndefined();
  expect(w.get('[role=alert]').text()).toContain('not empty');
  taken = false;
  await w.get('button.primary').trigger('click');
  await flushPromises();
  expect(w.emitted('put')?.[0]?.[0]).toEqual([1, 5]);
  // A place inside of the added cells would count itself.
  await w.setProps({ address: 'B4' });
  await w.findAll('input[type=radio]')[1]!.setValue(true);
  await w.get('button.primary').trigger('click');
  await flushPromises();
  expect(w.emitted('put')).toHaveLength(1);
  expect(w.get('[role=alert]').text()).toContain('its own cells');
  w.unmount();
});
it('shows one large number of a summary, compares two groups and offers no Excel chart', async () => {
  const data = {
    columns: [],
    rows: [
      { label: 'Rome', values: [], total: 150 },
      { label: '', values: [], total: 120 },
    ],
    totals: [],
    total: 270,
    skipped: 0,
    count: 5,
  };
  const config = { rows: 1, columns: 0, values: 2, calc: 'sum' as const, period: 'display' as const };
  const w = mount(SummaryChart, {
    props: { data, config, title: 'Amount by City', what: 'Sum of Amount', edit: true, handle: 'h' },
    global: { stubs: { SendTo: true } },
  });
  const press = (name: string) =>
    w
      .findAll('button')
      .find((b) => b.text().endsWith(name))!
      .trigger('click');
  expect(w.text()).toContain('Save chart in Excel');
  await press('Number');
  const words = () => w.get('svg[aria-labelledby] title').text();
  expect(words()).toBe('Sum of Amount: 270');
  expect(w.text()).not.toContain('Save chart in Excel');
  const [, number, against] = w.findAll('select');
  await number!.setValue('=Rome');
  await against!.setValue('=');
  expect(words()).toBe('Sum of Amount, Rome: 150. +30 (+25%) compared with (Empty)');
  // The parts of a whole are no amounts that differ by percent.
  await w.setProps({ config: { ...config, calc: 'share' } });
  expect(words()).toBe('Sum of Amount, Rome: 150%');
  w.unmount();
});
it('keeps the chosen kind of chart while a filter changes the numbers', async () => {
  let total = 270;
  const run = async () => ({
    columns: [],
    rows: [{ label: 'Rome', values: [], total }],
    totals: [],
    total,
    skipped: 0,
    count: 5,
  });
  const w = mount(SummaryPanel, {
    props: { title: 'Chart', headings: ['City', 'Amount'], run, scope: {} },
    global: { stubs: { SendTo: true } },
  });
  await flushPromises();
  await w
    .findAll('.chart-previews button')
    .find((b) => b.text().endsWith('Number'))!
    .trigger('click');
  total = 90;
  await w.setProps({ scope: {} });
  await flushPromises();
  expect(w.get('svg[aria-labelledby] title').text()).toBe('Sum of Amount: 90');
  w.unmount();
});
