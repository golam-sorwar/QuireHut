import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import { columnName } from '@/components/grid/grid';
import type { Place } from '@/notes/links/place';

function position(value: string) {
  const match = /^([A-Z]{1,3})([1-9]\d{0,6})$/.exec(value);
  if (!match) return;
  const col = [...match[1]!].reduce((n, c) => n * 26 + c.charCodeAt(0) - 64, 0);
  const row = Number(match[2]);
  if (col <= 16384 && row <= 5000000) return { row, col };
}
export function bounds(cells?: string) {
  const edges = cells?.split(':');
  if (!edges || edges.length > 2) return;
  const from = position(edges[0]!),
    to = position(edges.at(-1)!);
  if (!from || !to) return;
  const height = to.row - from.row + 1,
    width = to.col - from.col + 1;
  if (height < 1 || height > 50 || width < 1 || width > 16 || width * height > 200) return;
  return { row: from.row, column: from.col, width, height };
}
export function fits(cells: string | undefined, table: unknown): table is string[][] {
  const area = bounds(cells);
  return (
    !!area &&
    Array.isArray(table) &&
    table.length === area.height &&
    table.every((r) => Array.isArray(r) && r.length === area.width && r.every((v) => typeof v === 'string')) &&
    new TextEncoder().encode(JSON.stringify(table)).length <= 16384
  );
}
export function differences(place: Place, rows: string[][]) {
  const area = bounds(place.cells);
  if (!area || !fits(place.cells, rows) || !fits(place.cells, place.table)) throw new Error('Check the linked table size.');
  return rows.flatMap((row, i) =>
    row.flatMap((next, j) => {
      const previous = place.table![i]![j]!;
      return previous === next ? [] : [{ cell: columnName(area.column + j) + (area.row + i), previous, next }];
    }),
  );
}

// Delimited files use their own name for the sheet. A workbook must have the named sheet;
// never substitute its first sheet or guess how to read a different text format.
export function tableSource(place: Place, name: string) {
  if (name.length > 1024 || /[\\/\p{Cc}\p{Cs}]/u.test(name)) return;
  const format = (file: string) => /\.(csv|tsv|xlsx|xlsm|ods)$/i.exec(file)?.[1]?.toLowerCase();
  const kind = format(place.name);
  if (!kind || format(name) !== kind) return;
  if (kind === 'csv' || kind === 'tsv') {
    if (place.sheet !== undefined && (place.sheet !== place.name || name.length > 255)) return;
    return { ...place, name, sheet: place.sheet ? name : undefined };
  }
  if (!place.sheet && name !== place.name) return;
  return { ...place, name };
}

export async function readTable(file: OpenedFile, sheet?: string, cells?: string, release = false, options?: Place['reading']) {
  const area = bounds(cells);
  if (!area) throw new Error('Choose a smaller table.');
  try {
    const { rows } = (await call('runTool', {
      kind: 'table.link',
      handles: [file.handle],
      params: { ...area, sheet, options },
    })) as {
      rows: string[][];
    };
    if (!fits(cells, rows)) throw new Error('This table is too large to keep in a link. Choose fewer cells.');
    return rows;
  } finally {
    if (release) await call('runTool', { kind: 'table.close', handles: [file.handle], params: {} }).catch(() => {});
  }
}
