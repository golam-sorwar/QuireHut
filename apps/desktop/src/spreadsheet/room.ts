import type { GridRange } from '@/components/grid/grid';

/** What follows the last row and column of a sheet: their numbers in the file, and which later columns are hidden. */
export interface After {
  row: number;
  column: number;
  hidden: [number, number][];
}
const ROWS = 1048576,
  COLUMNS = 16384;
/** Empty rows and columns that are shown after the data. They only become part of the sheet when something is typed. */
export const ROOM = { rows: 50, columns: 10 };
export const rowsAfter = (after: After, count: number) => Math.max(0, Math.min(count, ROWS - after.row + 1));
export function columnsAfter(after: After, count = COLUMNS): number[] {
  const list: number[] = [];
  for (let c = after.column; c <= COLUMNS && list.length < count; c++) {
    const range = after.hidden.find(([from, to]) => c >= from && c <= to);
    if (range) c = range[1];
    else list.push(c);
  }
  return list;
}

/**
 * Enter and Tab can't leave the last cell of a sheet, or the last row that a filter shows. What is typed next would
 * replace the value that was just written, so it is refused until another cell is chosen.
 */
export function lastCell() {
  let held: string | undefined;
  const key = (row: number, column: number) => row + ',' + column;
  return {
    /** Remembers a cell that the selection could not leave, and says why. */
    stay(cell: { row: number; column: number }, now: GridRange, move: 'Enter' | 'Tab', back: boolean, filtered: boolean) {
      held = undefined;
      if (now.firstRow !== cell.row || now.firstColumn !== cell.column) return '';
      held = key(cell.row, cell.column);
      if (back) return `This is the first ${move === 'Enter' ? 'row' : 'column'}.`;
      if (move === 'Tab') return 'This is the last column of the sheet.';
      return filtered
        ? 'This is the last row shown. Clear the filter and the sorting to type below it.'
        : 'This is the last row of the sheet.';
    },
    /** Why typing cannot go on in this cell, or nothing. */
    refuses: (row: number, column: number) =>
      held === key(row, column) ? 'The value in this cell was just written. Press F2 to change it, or choose another cell.' : '',
    left(now: GridRange) {
      if (held !== key(now.firstRow, now.firstColumn)) held = undefined;
    },
  };
}
