import type { SheetView } from './view';

/** A result is one zero-based offset into the visible grid. Omit unstored
 * cells, even when the last used cell is many columns or rows away. */
export function findCells(view: SheetView, query: string) {
  const results: number[] = [];
  if (!query) return results;
  const needle = query.toLowerCase();
  const columns = new Map(view.columns.map((c, i) => [c, i]));
  const width = columns.size;
  if (view.table) {
    const table = view.table;
    const byId = new Map(table.rows.map((row) => [row.sourceRow, row.cells]));
    view.rows.forEach((row, i) => {
      const values = row === view.heading ? table.headers : byId.get(row);
      values?.forEach((value, j) => {
        if (j < width && value.toLowerCase().includes(needle)) results.push(i * width + j);
      });
    });
  } else {
    const positions = new Map(view.sheet.rows.map((row) => [row.row, row.cells]));
    view.rows.forEach((row, i) => {
      for (const cell of positions.get(row) ?? []) {
        const j = columns.get(cell.column);
        if (j !== undefined && cell.text.toLowerCase().includes(needle)) results.push(i * width + j);
      }
    });
  }
  return results;
}
