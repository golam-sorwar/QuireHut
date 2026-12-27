import { call } from '@/lib/bridge';
import type { SheetView } from './view';

export interface Calculation {
  name: string;
  expression: string;
}
export type Compute = (config: Config, calculated: Calculation, grant?: string) => Promise<Aggregate | undefined>;
export interface Config {
  calculated?: Calculation;
  rows: number;
  columns: number;
  values: number;
  calc: 'sum' | 'count' | 'average' | 'smallest' | 'largest' | 'share';
  period: 'display' | 'month' | 'quarter' | 'year';
}
export interface Detail {
  config: Config;
  row: string | null;
  column: string | null;
}
export interface Aggregate {
  sample?: { row: number; value: number }[];
  columns: string[];
  rows: { label: string; values: (number | null)[]; total: number | null }[];
  totals: (number | null)[];
  total: number | null;
  skipped: number;
  count: number;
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
// Send the three fields only, using the current source order and visible columns.
export async function project(view: SheetView, config: Config, detail?: Detail) {
  const ids = view.rows.filter((r) => r > view.heading);
  if (ids.length > 100000) throw Error('Filter the rows before making a summary.');
  const at = (i: number) => view.columns[i - 1]!;
  let chars = 0;
  const data = ids.map((r) => {
    const row = config.rows ? view.text(r, at(config.rows)) : 'All rows';
    const col = config.columns ? view.text(r, at(config.columns)) : '';
    const value = config.calc === 'count' || config.values === -1 ? '' : (view.cell(r, at(config.values))?.raw ?? '');
    chars += row.length + col.length + value.length + 10;
    if (chars > 2_000_000) throw Error('Filter the rows before making a summary.');
    return [row, col, value];
  });
  const result = await call('runTool', {
    kind: 'sheet.aggregate',
    handles: [],
    params: { data, config, convention: view.table?.dateConvention ?? view.sheet.dateConvention, detail },
  });
  if (detail) return (result as { matches: number[] }).matches.map((i) => ids[i]!);
  return result as Aggregate;
}
