import { mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import type { WorkMenu } from '@/components/work/action';
import SheetToolbar from '@/spreadsheet/SheetToolbar.vue';
import { decimals, homeCurrency, sheetMenus, type Formatting } from '@/spreadsheet/commands';
import { drawn } from '@/spreadsheet/highlight';
import { freeName, sheetTabs } from '@/spreadsheet/tabs';

const formatting = (more: Partial<Formatting> = {}): Formatting => ({
  look: {},
  text: '1234.5',
  disabled: false,
  apply: vi.fn(),
  insert: vi.fn(),
  ...more,
});

it('adds and removes decimals from what the cell shows and keeps its kind', () => {
  expect(decimals({}, '1,234.5', 1)).toEqual({ format: 'number', decimals: 2 });
  expect(decimals({}, '12', -1)).toEqual({ format: 'number', decimals: 0 });
  expect(decimals({}, '12.50%', -1)).toEqual({ format: 'percent', decimals: 1 });
  expect(decimals({}, '€1,250.00', 1)).toEqual({ format: 'currency', symbol: '€', decimals: 3 });
  expect(decimals({ format: 'currency', symbol: '£', decimals: 10 }, '£1', 1)).toEqual({
    format: 'currency',
    symbol: '£',
    decimals: 10,
  });
});

it('offers the currency of the region first and dollars when the region is unknown', () => {
  expect(homeCurrency('en-IE')).toBe('€');
  expect(homeCurrency('en-GB')).toBe('£');
  expect(homeCurrency('ja-JP')).toBe('¥');
  expect(homeCurrency('en')).toBe('$');
});

it('shows only the menus and commands that a sheet can use', () => {
  const run = vi.fn();
  const plain = sheetMenus({ save: { run }, find: { run } });
  expect(plain.File.map((e) => e.label)).toEqual(['Save a copy']);
  expect(plain.Format).toEqual([]);
  expect(plain.View).toEqual([]);
  const f = formatting({ look: { bold: true } });
  const full = sheetMenus({ freezeRow: { run }, hideColumn: { run, disabled: true, note: 'smaller files only' } }, f);
  const text = full.Format.find((e) => e.label === 'Text') as WorkMenu;
  expect(text.items.find((e) => e.label === 'Bold')).toMatchObject({ checked: true });
  const hide = full.View.find((e) => e.label === 'Hide and show') as WorkMenu;
  expect(hide.items[0]).toMatchObject({ label: 'Hide column (smaller files only)', disabled: true });
});

it('names every toolbar button and formats without opening a panel', async () => {
  const f = formatting({ look: { italic: true, size: 12 } });
  const paint = vi.fn();
  const w = mount(SheetToolbar, {
    props: { zoom: 100, commands: { filter: { run: vi.fn(), on: true } }, formatting: f, onPaint: paint },
  });
  for (const button of w.findAll('button')) expect(button.attributes('aria-label') || button.text()).toBeTruthy();
  await w.get('[aria-label=Bold]').trigger('click');
  await w.get('[aria-label=Italic]').trigger('click');
  await w.get('[aria-label="Larger text"]').trigger('click');
  await w.get('[aria-label="Paint formatting"]').trigger('click');
  expect(f.apply).toHaveBeenNthCalledWith(1, { bold: true });
  expect(f.apply).toHaveBeenNthCalledWith(2, { italic: false });
  expect(f.apply).toHaveBeenNthCalledWith(3, { size: 13 });
  expect(paint).toHaveBeenCalledOnce();
  expect(w.get('[aria-label=Filter]').attributes('aria-pressed')).toBe('true');
  w.unmount();
});

it('draws lines, places text and drops what was cleared', () => {
  const look = { fill: '#ffee00', colour: '#111111', size: 16, underline: true, strike: true, valign: 'top' };
  expect(drawn(look)).toMatchObject({ line: 'underline line-through', place: 'start', pixels: 16, fill: '#ffee00' });
  expect(drawn(look, { fill: 'none', colour: 'auto', underline: false, size: 9 })).toMatchObject({
    fill: undefined,
    colour: undefined,
    line: 'line-through',
    pixels: 12,
  });
  expect(drawn(look, { reset: true })).toMatchObject({ fill: undefined, line: undefined, pixels: undefined });
});

it('keeps sheet changes in view while another sheet is open', () => {
  const file = [{ name: 'January' }, { name: 'February' }, { name: 'Notes', hidden: true }];
  const tabs = sheetTabs(
    file,
    new Map([
      [
        'January',
        [
          { op: 'renameSheet', name: 'Start' },
          { op: 'moveSheet', at: 2 },
          { op: 'addSheet', name: 'Sheet1' },
        ],
      ],
      ['February', [{ op: 'showSheet', name: 'Notes' }, { op: 'deleteSheet' }]],
    ]),
  );
  expect(tabs).toEqual([
    { name: 'February', hidden: false, source: 'February', removed: true },
    { name: 'Start', hidden: false, source: 'January' },
    { name: 'Notes', hidden: false, source: 'Notes' },
    { name: 'Sheet1', hidden: false },
  ]);
  expect(sheetTabs(file, new Map([['January', []]])).map((t) => t.name)).toEqual(['January', 'February', 'Notes']);
});

it('suggests a sheet name that is free and short enough for a workbook', () => {
  expect(freeName('Sheet', ['sheet1', 'Data'])).toBe('Sheet2');
  expect(freeName('Sales copy', ['Sales'])).toBe('Sales copy');
  expect(freeName('Sales copy', ['SALES COPY'])).toBe('Sales copy 2');
  expect(freeName('x'.repeat(40), ['x'.repeat(31)])).toHaveLength(31);
});
