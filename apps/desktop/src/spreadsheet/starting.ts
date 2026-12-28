import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import type { DataTable } from '@/lib/data';
import { openReviewedTable, openTool } from '@/lib/store';

/** Cells for a new workbook, until it is open. */
export const starting = new Map<string, string[][]>();
/** Opens a table as a new workbook that can be edited at once. A very long one opens to read and to save as a copy. */
export async function openAsNewSheet(table: DataTable) {
  const cells = [table.headers, ...table.rows.map((row) => row.cells)];
  if (cells.length * table.headers.length > 10_000) return openReviewedTable(table, undefined, true);
  const file = (await call('runTool', { kind: 'sheet.new', handles: [], params: {} })) as OpenedFile;
  starting.set(file.handle, cells);
  openTool('data-studio', [file]);
}
