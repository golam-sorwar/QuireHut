import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import type { DataTable } from '@/lib/data';
import { openReviewedTable, openTool } from '@/lib/store';
import { typed, type Edit } from './edit';

/** Cells for a new workbook, until it is open. */
export const starting = new Map<
  string,
  { cells: string[][]; read: (value: string, column: number, row: number) => Partial<Edit> }
>();
const places = (value: string) => /^-?\d+\.(\d+)$/.exec(value)?.[1]?.length ?? 0;
/** Reads each cell so that it looks as it was written. A price such as 12.50 keeps its two decimals. The name of a
 * version, such as 1.10, is no number. Only a heading or a name such as 1.10.2 beside it tells them apart, as a sum
 * must never lose a price that was written with fewer decimals. */
export function asWritten(rows: string[][], kinds?: string[][]) {
  const names = new Set<number>();
  if (!kinds)
    for (const [i, row] of rows.entries())
      for (const [j, v] of row.entries()) if (/^v?\d+(\.\d+){2,}$/i.test(v) || (!i && /\bversions?\b/i.test(v))) names.add(j);
  return (value: string, column: number, row = 0): Partial<Edit> => {
    const read = typed(value, false),
      decimals = places(value);
    if (kinds && value) {
      const kind = kinds[row - 1]?.[column];
      if (kind === 'boolean') return { kind: 'boolean', value: value.toUpperCase() };
      if (kind !== 'number' || /^-0(?:\.0+)?$/.test(value) || decimals > 10) return { kind: 'text', value };
    }
    if (read.kind !== 'number' || !decimals) return read;
    if (names.has(column)) return { kind: 'text', value };
    return value.endsWith('0') && decimals <= 10 ? { ...read, style: { format: 'number', decimals } } : read;
  };
}
/** Opens a table as a new workbook that can be edited at once. A very long one opens to read and to save as a copy. */
export async function openAsNewSheet(table: DataTable, current: () => boolean = () => true, kinds?: string[][]) {
  const cells = [table.headers, ...table.rows.map((row) => row.cells)];
  if (cells.length * table.headers.length > 10_000) {
    openReviewedTable(table, undefined, true);
    return true;
  }
  const read = asWritten(cells, kinds);
  cells.forEach((row, n) => row.forEach((value, i) => read(value, i, n)));
  const file = (await call('runTool', { kind: 'sheet.new', handles: [], params: {} })) as OpenedFile;
  if (!current()) {
    await call('forget', { handles: [file.handle] });
    return false;
  }
  starting.set(file.handle, { cells, read });
  openTool('data-studio', [file]);
  return true;
}
