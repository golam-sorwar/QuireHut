import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import type { DataTable } from '@/lib/data';
import { openReviewedTable, openTool } from '@/lib/store';
import { typed, type Edit } from './edit';

/** Cells for a new workbook, until it is open. */
export const starting = new Map<string, string[][]>();
const places = (value: string) => /^-?\d+\.(\d+)$/.exec(value)?.[1]?.length ?? 0;
/** Reads each cell so that it looks as it was written. A price such as 12.50 keeps its two decimals. In a column where
 * they differ, such as 1.9 and 1.10, a last nought says that these are names of versions and not numbers. */
export function asWritten(rows: string[][]) {
  const names = new Set<number>();
  for (let j = 0; j < Math.max(0, ...rows.map((r) => r.length)); j++) {
    const values = rows.map((r) => r[j] ?? '').filter((v) => places(v));
    if (new Set(values.map(places)).size > 1 && values.some((v) => v.endsWith('0'))) names.add(j);
  }
  return (value: string, column: number): Partial<Edit> => {
    const read = typed(value, false),
      decimals = places(value);
    if (read.kind !== 'number' || !decimals) return read;
    if (names.has(column)) return { kind: 'text', value };
    return value.endsWith('0') && decimals <= 10 ? { ...read, style: { format: 'number', decimals } } : read;
  };
}
/** Opens a table as a new workbook that can be edited at once. A very long one opens to read and to save as a copy. */
export async function openAsNewSheet(table: DataTable) {
  const cells = [table.headers, ...table.rows.map((row) => row.cells)];
  if (cells.length * table.headers.length > 10_000) return openReviewedTable(table, undefined, true);
  const file = (await call('runTool', { kind: 'sheet.new', handles: [], params: {} })) as OpenedFile;
  starting.set(file.handle, cells);
  openTool('data-studio', [file]);
}
