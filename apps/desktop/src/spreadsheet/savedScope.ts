import type { GridRange } from '@/components/grid/grid';
import type { SheetView } from './view';

export interface SavedRows {
  all: number;
  visible: [position: number, source: number][];
}

/** Excel omits empty rows, not formulas without results. A delimited record can have only empty fields. */
export function savedRows({ sheet, rows, heading }: SheetView): SavedRows {
  const ids = new Set<number>();
  let all = 0;
  for (const { row, cells } of sheet.rows) {
    if (row <= heading || (!sheet.delimiter && !cells.some((c) => c.raw !== '' || c.formula !== null))) continue;
    all++;
    // Above the larger destination limit, only the total is needed to refuse the transfer.
    if (all <= 10_000) ids.add(row);
  }
  const visible: SavedRows['visible'] = [];
  if (all <= 10_000)
    rows.forEach((row, i) => {
      if (ids.has(row)) visible.push([i + 1, row]);
    });
  return { all, visible };
}

/** Intersect before dropping display positions. Blank lines still occupy cells in the selection. */
export function savedScope({ all, visible }: SavedRows, { firstRow, lastRow }: GridRange) {
  const selected = visible.filter(([at]) => firstRow <= at && at <= lastRow);
  return {
    all,
    visible: visible.length,
    selected: selected.length,
    read: async (choice: 'selected' | 'visible') => (choice === 'selected' ? selected : visible).map(([, row]) => row),
  };
}
