import { reactive } from 'vue';
import { call } from '@/lib/bridge';
import type { SheetView } from './view';

export interface Calculation {
  name: string;
  expression: string;
}
export type Compute = (config: Config, calculated: Calculation, grant?: string) => Promise<Aggregate | undefined>;
export type Calc = 'sum' | 'count' | 'average' | 'smallest' | 'largest' | 'share' | 'shareRow' | 'shareColumn';
/** One more value beside the first. */
export interface Measure {
  values: number;
  calc: Calc;
}
export interface Config {
  calculated?: Calculation;
  currencyColumn?: number;
  rows: number;
  columns: number;
  values: number;
  calc: Calc;
  period: 'display' | 'month' | 'quarter' | 'year';
  more?: Measure[];
}
export interface Detail {
  config: Config;
  row: string | null;
  column: string | null;
}
export interface Aggregate {
  sample?: { row: number; value: number }[];
  mixedCurrencies?: boolean;
  columns: string[];
  rows: { label: string; values: (number | null)[]; total: number | null }[];
  totals: (number | null)[];
  total: number | null;
  skipped: number;
  count: number;
}

export interface ChartState {
  custom: string;
  style: string;
  palette: number;
  labels: boolean;
  /** The group of the large number and the one it is compared with: “=” and its name, or nothing for everything. */
  group: string;
  against: string;
}
export const plainChart = (): ChartState =>
  reactive({ custom: '', style: 'Auto', palette: 0, labels: true, group: '', against: '' });

export const calcs: { id: Calc; label: string }[] = [
  { id: 'sum', label: 'Sum' },
  { id: 'count', label: 'Count rows' },
  { id: 'average', label: 'Average' },
  { id: 'smallest', label: 'Smallest' },
  { id: 'largest', label: 'Largest' },
  { id: 'share', label: '% of everything' },
  { id: 'shareRow', label: '% of the row' },
  { id: 'shareColumn', label: '% of the column' },
];
export const percent = (calc: Calc) => calc.startsWith('share');
/** More values than this do not fit beside each other. */
export const MOST_VALUES = 4;

export interface Figures {
  heads: { text: string; calc: Calc; column: string | null }[];
  rows: { label: string; cells: (number | null)[] }[];
  totals: (number | null)[];
}
/** Puts the answers for several values into one table. Each group of columns has every value next to the others. */
export function together(measures: { name: string; calc: Calc; answer: Aggregate }[], cross: boolean): Figures {
  const first = measures[0]!;
  const several = measures.length > 1;
  const union = (of: (a: Aggregate) => string[]) => [...new Set(measures.flatMap((m) => of(m.answer)))];
  const columns = cross ? union((a) => a.columns) : [];
  const found = measures.map((m) => new Map(m.answer.rows.map((r) => [r.label, r])));
  const heads = [
    ...columns.flatMap((column) =>
      measures.map((m) => ({ text: (column || '(Empty)') + (several ? ' · ' + m.name : ''), calc: m.calc, column })),
    ),
    ...measures.map((m) => ({ text: several ? (cross ? 'Total · ' : '') + m.name : 'Total', calc: m.calc, column: null })),
  ];
  const line = (of: (i: number) => { values: (number | null)[]; total: number | null } | undefined) => [
    ...columns.flatMap((column) =>
      measures.map((m, i) => {
        const at = m.answer.columns.indexOf(column);
        return at < 0 ? null : (of(i)?.values[at] ?? null);
      }),
    ),
    ...measures.map((_, i) => of(i)?.total ?? null),
  ];
  const labels = several ? union((a) => a.rows.map((r) => r.label)) : first.answer.rows.map((r) => r.label);
  return {
    heads,
    rows: labels.map((label) => ({ label, cells: line((i) => found[i]!.get(label)) })),
    totals: line((i) => ({ values: measures[i]!.answer.totals, total: measures[i]!.answer.total })),
  };
}

export const SUMMARY_MIN_WIDTH = 260;
export const SUMMARY_DEFAULT_WIDTH = 360;
export const SUMMARY_MAX_WIDTH = 720;
export const SUMMARY_MIN_GRID_WIDTH = 280;

export function clampSummaryWidth(width: number, containerWidth?: number) {
  const max =
    containerWidth && Number.isFinite(containerWidth) && containerWidth > 0
      ? Math.max(SUMMARY_MIN_WIDTH, Math.min(SUMMARY_MAX_WIDTH, Math.floor(containerWidth - SUMMARY_MIN_GRID_WIDTH)))
      : SUMMARY_MAX_WIDTH;
  const safe = Number.isFinite(width) ? width : SUMMARY_DEFAULT_WIDTH;
  return Math.max(SUMMARY_MIN_WIDTH, Math.min(max, Math.round(safe)));
}

export function suggest(labels: string[]): Config {
  const match = (test: RegExp) => labels.findIndex((l) => test.test(l)) + 1;
  const values = match(/total|amount|revenue|^sum$|balance/i) || match(/price|qty|quantity|cost/i);
  const rows = match(/campus|region|country|category|department|city|group|branch|team|product/i) || 1;
  const col = match(/status|state|type|method/i);
  return { rows, columns: col === rows ? 0 : col, values: values || rows, calc: values ? 'sum' : 'count', period: 'display' };
}

// Small sheets can include pasted or cleaned rows without any corresponding file.
// Project only the fields needed for the calculation, in the current view order.
export async function project(view: SheetView, config: Config, detail?: Detail) {
  const ids = view.rows.filter((r) => r > view.heading);
  if (ids.length > 100000) throw Error('Filter the rows before making a summary.');
  const at = (i: number) => view.columns[i - 1]!;
  const currency = !detail && config.calc !== 'count' && config.currencyColumn ? at(config.currencyColumn) : undefined;
  let chars = 0;
  const data = ids.map((r) => {
    const row = config.rows ? view.text(r, at(config.rows)) : 'All rows';
    const col = config.columns ? view.text(r, at(config.columns)) : '';
    const value = config.calc === 'count' || config.values === -1 ? '' : (view.cell(r, at(config.values))?.raw ?? '');
    const code = currency === undefined ? undefined : (view.cell(r, currency)?.raw ?? '');
    chars += row.length + col.length + value.length + 10 + (code === undefined ? 0 : code.length + 3);
    if (chars > 2_000_000) throw Error('Filter the rows before making a summary.');
    return code === undefined ? [row, col, value] : [row, col, value, code];
  });
  const result = await call('runTool', {
    kind: 'sheet.aggregate',
    handles: [],
    params: { data, config, convention: view.table?.dateConvention ?? view.sheet.dateConvention, detail },
  });
  if (detail) return (result as { matches: number[] }).matches.map((i) => ids[i]!);
  return result as Aggregate;
}
