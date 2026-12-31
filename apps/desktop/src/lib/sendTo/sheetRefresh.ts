/** New rows for cells of a sheet: which values would go where, before anything changes. */
import type { LinkedDifference } from '@/bindings/LinkedDifference';
import { sensitive } from '@/components/devtools/api/cover';
import { columnName } from '@/components/grid/grid';
import { MASKED_SECRET } from '@/lib/devtools';
import { typed, type Edit } from '@/spreadsheet/edit';
import type { Arrival } from './route';
import { compareRows } from './snapshots';

/** A cell as the sheet gives it. */
export type SheetValue = [kind: string, raw: string, formula: string | null];
/** One change of a sheet can have this many cells. */
export const mostCells = 10_000;

/** A value as a person would type it, so that a text such as 0042 or 12 stays a text when it is written again. */
export function entered(kind: string, raw: string): string {
  if (!raw) return '';
  if (kind === 'number' && typed(raw, true).kind === 'number') return raw;
  if (kind === 'boolean') return /^(1|true)$/i.test(raw) ? 'TRUE' : 'FALSE';
  if (kind === 'date' && typed(raw, true).kind === 'date') return raw;
  return raw.startsWith("'") || typed(raw, true).kind !== 'text' ? "'" + raw : raw;
}
export const plainValue = (value: string) => (value.startsWith("'") ? value.slice(1) : value);
/** Empty rows and columns at the end hold nothing that could be replaced. */
function trimmed(rows: string[][]) {
  const last = rows.findLastIndex((row) => row.some(Boolean));
  const width = Math.max(0, ...rows.map((row) => row.findLastIndex(Boolean) + 1));
  return rows.slice(0, last + 1).map((row) => row.slice(0, width));
}
/** The values of the chosen cells. Formulas are never replaced. */
export function valuesOf(cells: SheetValue[][]) {
  if (cells.some((row) => row.some(([, , formula]) => formula != null)))
    throw Error('These cells have formulas. Select only the cells that hold values, with their headings.');
  return trimmed(cells.map((row) => row.map(([kind, raw]) => entered(kind, raw))));
}
const list = (names: string[]) => names.slice(0, 5).join(', ') + (names.length > 5 ? ` and ${names.length - 5} more` : '');

/** Puts the columns of the new rows under the headings that are there. Their order in the answer does not matter. */
export function arrange(before: string[][], arrival: Arrival): { after: string[][]; unused: string[] } {
  const [names = [], ...data] = arrival.rows;
  const incoming = names.map((name) => name.trim());
  if (!incoming.length || incoming.some((name) => !name) || new Set(incoming).size !== incoming.length)
    throw Error('The new rows need one heading for each column, and no heading twice.');
  const headings = before.length ? before[0]!.map((name) => plainValue(name).trim()) : incoming;
  if (headings.some((name) => !name) || new Set(headings).size !== headings.length)
    throw Error('The first selected row must have a heading for each column, and no heading twice.');
  const from = headings.map((name) => incoming.indexOf(name));
  const missing = headings.filter((_, i) => from[i]! < 0);
  if (missing.length) throw Error(`The new rows have no column called ${list(missing)}. Nothing was changed.`);
  // A column that holds only texts, such as codes, goes on holding texts.
  const textual = headings.map((_, c) => {
    const held = before
      .slice(1)
      .map((row) => row[c]!)
      .filter(Boolean);
    return held.length > 0 && held.every((value) => typed(value, true).kind === 'text');
  });
  const covered = headings.filter(
    (_, c) =>
      data.some((row) => row[from[c]!]?.includes(MASKED_SECRET)) &&
      before.slice(1).some((row) => row[c] && !row[c].includes(MASKED_SECRET)),
  );
  if (covered.length)
    throw Error(`Secret values are covered in ${list(covered)}. Select cells without this column, or they would be lost.`);
  const rows = data.map((row, r) =>
    from.map((source, c) => {
      const value = row[source] ?? '',
        kind = arrival.kinds?.[r]?.[source];
      if (kind) return entered(kind === 'number' || kind === 'boolean' ? kind : 'text', value);
      return textual[c] ? entered('text', value) : entered(typed(value, true).kind ?? 'text', value);
    }),
  );
  return {
    after: [before[0] ?? incoming.map((name) => entered('text', name)), ...rows],
    unused: incoming.filter((name) => !headings.includes(name)),
  };
}
/** The difference as it is shown. Values under a heading that names a secret stay covered. */
export function shownDifference(before: string[][], after: string[][]): LinkedDifference {
  const difference = compareRows(before, after);
  const hidden = (after[0] ?? before[0] ?? []).map((name) => sensitive(plainValue(name)));
  const cover = (value: string | null) => value && '••••••••';
  return {
    ...difference,
    cells: difference.cells.map((cell) =>
      cell.row && hidden[cell.column] ? { ...cell, before: cover(cell.before), after: cover(cell.after) } : cell,
    ),
  };
}
/** Only cells that differ are written, so the look and everything else stays. Rows that are gone become empty. */
export function editsFor(before: string[][], after: string[][], at: { row: number; column: number }): Edit[] {
  return compareRows(before, after, Infinity).cells.map((cell) => ({
    row: at.row + cell.row,
    column: at.column + cell.column,
    ...typed(cell.after ?? '', true),
  }));
}
export function cellsOf(at: { row: number; column: number }, rows: number, columns: number) {
  return `${columnName(at.column)}${at.row}:${columnName(at.column + columns - 1)}${at.row + rows - 1}`;
}

/** What a sheet remembers on this computer about where its rows come from. It holds no address and no secret. */
export interface SheetLink {
  key: string;
  cells: string;
  request?: { id: string; name: string; request: number; title: string };
}
const text = (value: unknown, most: number): value is string =>
  typeof value === 'string' && !!value && value.length <= most && !/[\p{Cc}\p{Cs}]/u.test(value);
/** The kept links by the name of their sheet. Anything that does not look like one is left out. */
export function readLinks(kept: unknown): Record<string, SheetLink> {
  if (!kept || typeof kept !== 'object') return {};
  return Object.fromEntries(
    Object.entries(kept as Record<string, SheetLink | null>).flatMap(([sheet, link]) => {
      if (!link || !text(link.key, 64) || !text(link.cells, 40)) return [];
      const { key, cells, request: r } = link;
      const good =
        r && text(r.id, 64) && text(r.name, 1024) && text(r.title, 1024) && Number.isSafeInteger(r.request) && r.request > 0;
      return [[sheet, { key, cells, ...(good ? { request: r } : {}) }]];
    }),
  );
}
