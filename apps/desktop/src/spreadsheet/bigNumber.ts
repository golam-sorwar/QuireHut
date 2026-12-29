import { columnName } from '@/components/grid/grid';
import type { Edit } from './edit';

/** One large number with its name, and what it is compared with. */
export type How = 'sum' | 'average' | 'count' | 'smallest' | 'largest' | 'cell';
export const hows: [How, string][] = [
  ['sum', 'Sum'],
  ['average', 'Average'],
  ['count', 'Count of filled cells'],
  ['smallest', 'Smallest'],
  ['largest', 'Largest'],
  ['cell', 'One cell'],
];
/** What the worker says about a group of cells. */
export interface Found {
  count: number;
  numbers: number;
  /** All of its numbers are dates. */
  dates: boolean;
  /** The first filled cell as it is shown. */
  text: string;
  sum: number | null;
  average: number | null;
  smallest: number | null;
  largest: number | null;
  /** Some of the filled cells are not shown. */
  hidden?: boolean;
}
export function valueOf(found: Found, how: How): number | null {
  if (how === 'count') return found.count;
  if (how === 'cell') return found.count === 1 ? found.sum : null;
  // A sum of days means nothing.
  if (found.dates && how !== 'smallest' && how !== 'largest') return null;
  return found[how];
}
export const signed = (n: number, digits = 2) =>
  new Intl.NumberFormat(undefined, { maximumFractionDigits: digits, signDisplay: 'exceptZero' }).format(n);
export interface Change {
  difference: number;
  /** Nothing when the other value is 0. */
  percent: number | null;
}
export function changed(value: number | null, other: number | null | undefined): Change | undefined {
  if (value == null || other == null) return;
  const difference = value - other;
  return { difference, percent: other ? (difference / Math.abs(other)) * 100 : null };
}
/** Such as “+120 (+12.5%)”. */
export const changeWords = ({ difference, percent }: Change) =>
  signed(difference) + (percent == null ? '' : ` (${signed(percent, 1)}%)`);
/** A large value is shortened only when it would not fit. Its full form stays in the name of the picture. */
export function large(n: number, room = 12) {
  const full = new Intl.NumberFormat(undefined, { maximumFractionDigits: 2 }).format(n);
  if (full.length <= room) return full;
  return new Intl.NumberFormat(undefined, { notation: 'compact', maximumFractionDigits: 1 }).format(n);
}

export type Area = [firstRow: number, firstColumn: number, lastRow: number, lastColumn: number];
export const meets = (a: Area, b: Area) => a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3];
const cells = ([a, b, c, d]: Area) => {
  const from = '$' + columnName(b) + '$' + a;
  return a === c && b === d ? from : from + ':$' + columnName(d) + '$' + c;
};
const names = { sum: 'SUM', average: 'AVERAGE', count: 'COUNTA', smallest: 'MIN', largest: 'MAX' } as const;
const formula = (how: How, area: Area) => (how === 'cell' ? cells(area) : `${names[how]}(${cells(area)})`);
export interface Tile {
  how: How;
  name: string;
  area: Area;
  value: number;
  date: boolean;
  other?: { name: string; area: Area; value: number };
}
/** Words that no program takes for a formula. */
const words = (text: string) => text.replace(/^[=\s]+/, '');
/** The tile as cells with live formulas, from the cell in `row` and `column` on. */
export function asCells(tile: Tile, row: number, column: number): { text: string[][]; looks: Edit[] } {
  const at = (r: number, c: number) => columnName(column + c) + (row + r),
    whole = (n: number) => (Number.isInteger(n) ? 0 : 2);
  const text = [
    [words(tile.name), ''],
    ['=' + formula(tile.how, tile.area), ''],
  ];
  const looks: Edit[] = [
    {
      row: 1,
      column: 0,
      style: {
        bold: true,
        size: 14,
        align: 'left',
        ...(tile.date ? { format: 'date' } : { format: 'number', decimals: whole(tile.value) }),
      },
    },
  ];
  if (tile.other && !tile.date) {
    const other = formula(tile.how, tile.other.area),
      difference = at(1, 0) + '-' + other;
    text.push(['=' + difference, `=IF(${other}=0,"",(${difference})/ABS(${other}))`]);
    text.push([words('Compared with ' + tile.other.name), '']);
    looks.push(
      {
        row: 2,
        column: 0,
        style: { align: 'left', format: 'number', decimals: Math.max(whole(tile.value), whole(tile.other.value)) },
      },
      { row: 2, column: 1, style: { align: 'left', format: 'percent', decimals: 1 } },
    );
  }
  return { text, looks };
}
