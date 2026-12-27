import { it, expect } from 'vitest';
import {
  FIT_ROW_LIMIT,
  MAX_COLUMN_WIDTH,
  MIN_COLUMN_WIDTH,
  fit,
  numeric,
  covers,
  rememberSample,
} from '@/spreadsheet/presentation';
import { plainSheet, sheetView, usedRows } from '@/spreadsheet/view';
import { book, sheet } from './workspace-examples';

it('measures bounded cells and reserves a filter button for long headings', () => {
  expect(
    fit([
      ['A', 'Customer number', 'B'],
      ['1', '012', 'x'.repeat(10000)],
    ]),
  ).toEqual([MIN_COLUMN_WIDTH, 160, MAX_COLUMN_WIDTH]);
  expect(numeric('0012')).toBe(false);
  expect(numeric('123.50')).toBe(true);
  expect(numeric('12 Jan 2027')).toBe(false);
});

it('limits auto-fit sampling to the first 200 rows', () => {
  const rows = Array.from({ length: FIT_ROW_LIMIT + 10 }, (_, i) => [i >= FIT_ROW_LIMIT ? 'x'.repeat(200) : 'ok']);
  expect(fit(rows)).toEqual([MIN_COLUMN_WIDTH]);
  expect(fit([])).toEqual([]);
});

it('uses file widths when present and auto-fits missing widths from the first 200 rows', () => {
  const withFileWidths = sheetView(
    'file-widths',
    null,
    book,
    { name: sheet.name, rows: 4, columns: 2, hidden: false },
    { ...sheet, widths: [185, 92] },
  );
  expect(withFileWidths.widths).toEqual([185, 92]);

  const noFileWidths = sheetView(
    'auto-widths',
    null,
    book,
    { name: sheet.name, rows: 220, columns: 3, hidden: false },
    {
      ...sheet,
      widths: [],
      heading: 1,
      rows: [
        {
          row: 1,
          cells: [
            { column: 1, text: 'ID', raw: 'ID', kind: 'text', formula: null, look: 0, doubtful: false },
            { column: 2, text: 'Description', raw: 'Description', kind: 'text', formula: null, look: 0, doubtful: false },
            { column: 3, text: '', raw: '', kind: 'text', formula: null, look: 0, doubtful: false },
          ],
        },
        {
          row: 215,
          cells: [
            { column: 1, text: 'x'.repeat(200), raw: 'x'.repeat(200), kind: 'text', formula: null, look: 0, doubtful: false },
          ],
        },
      ],
    },
  );
  expect(noFileWidths.widths[0]).toBe(MIN_COLUMN_WIDTH);
  expect(noFileWidths.widths[1]).toBeGreaterThan(MIN_COLUMN_WIDTH);
  expect(noFileWidths.widths[1]).toBeLessThanOrEqual(MAX_COLUMN_WIDTH);
  expect(noFileWidths.widths[2]).toBe(120);
});

it('counts only used data rows so a blank 1000-row sheet reports 0 rows instead of 999', () => {
  const blankView = sheetView(
    'blank',
    null,
    { name: 'Untitled.xlsx', kind: 'xlsx', sheets: [{ name: 'Sheet1', hidden: false, rows: 1000, columns: 52 }], notices: [] },
    { name: 'Sheet1', hidden: false, rows: 1000, columns: 52 },
    {
      ...sheet,
      name: 'Sheet1',
      heading: 1,
      rows: [],
      widths: [],
    },
  );
  expect(blankView.allRows).toHaveLength(1000);
  expect(usedRows(blankView)).toBe(0);

  const table = {
    sourceName: 'Sample',
    sourceKind: 'clipboard' as const,
    headers: ['Name', 'Value'],
    rows: [
      { sourceRow: 2, cells: ['Alpha', '10'] },
      { sourceRow: 3, cells: ['', ''] },
      { sourceRow: 4, cells: ['Beta', '20'] },
    ],
    sheetName: null,
    availableSheets: [],
    delimiter: null,
    dateConvention: 'ymd',
    encoding: 'utf-8',
    warnings: [],
    columns: [],
  };
  const tableView = sheetView(
    'table',
    null,
    book,
    { name: sheet.name, rows: 4, columns: 2, hidden: false },
    plainSheet(table, sheet.name, 1),
    undefined,
    table,
  );
  expect(usedRows(tableView)).toBe(2);
  tableView.order = [1, 2];
  expect(usedRows(tableView, true)).toBe(1);
  expect(usedRows(tableView, false)).toBe(2);
});

it('keeps only small session previews, excluding password and token columns', () => {
  rememberSample('one', [
    ['user', 'Password', 'token'],
    ['az', 'hidden', 'secret'],
  ]);
  expect(covers.get('one')?.[1]).toEqual(['az', '•••', '•••']);
  for (let i = 0; i < 60; i++) rememberSample(String(i), [['a']]);
  expect(covers.size).toBeLessThanOrEqual(24);
});
