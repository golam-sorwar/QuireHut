/** New rows for cells of a sheet: which values would go where, before anything changes. */
import type { LinkedDifference } from '@/bindings/LinkedDifference';
import { sensitive } from '@/components/devtools/api/cover';
import { columnName } from '@/components/grid/grid';
import { MASKED_SECRET } from '@/lib/devtools';
import { typed, type Edit } from '@/spreadsheet/edit';
import type { Arrival } from './route';
import { compareRows } from './snapshots';

/** A cell as the sheet gives it. A date has its day in the form 2024-03-15, or nothing where a number says it better.
 * An empty cell that shows days has the empty text there. */
export type SheetValue = [kind: string, raw: string, formula: string | null, day?: string];
/** One change of a sheet can have this many cells. */
export const mostCells = 10_000;

const digits = (text: string) => text.replace(/e.*$/i, '').replace(/[-.]/g, '').replace(/^0+/, '').length;
/** What a value of a refresh stands for. A number can be very large or small, and a day can have a time. */
export function meant(value: string): Pick<Edit, 'kind' | 'value'> {
  const day = /^(?:19|[2-9]\d)\d\d-\d\d-\d\d(?:T(?:[01]\d|2[0-3]):[0-5]\d:[0-5]\d)?$/.test(value);
  if (/^\d{4}-\d\d-\d\d/.test(value))
    return { kind: day && typed(value.slice(0, 10), true).kind === 'date' ? 'date' : 'text', value };
  if (/^-?(?:0|[1-9]\d*)(?:\.\d+)?(?:e[+-]?\d+)?$/i.test(value) && digits(value) <= 15 && Math.abs(Number(value)) < 1e308)
    return { kind: 'number', value };
  return typed(value, true);
}
/** A whole number with more digits than a spreadsheet keeps. It is an ID more often than an amount. */
const isLong = (raw: string) => /^-?\d+$/.test(raw) && digits(raw.replace(/0+$/, '')) > 15;
/** A number with the 15 digits that a spreadsheet keeps. */
function rounded(raw: string) {
  const n = Number(Number(raw).toPrecision(15)),
    plain = String(n);
  return digits(plain) <= 15 ? plain : n.toExponential();
}
/** A day as a file or an answer writes it, such as 2024-03-15 10:30. A time of another time zone stays a text. */
function dayIn(text: string) {
  const m = /^(\d{4}-\d\d-\d\d)(?:[T ](\d\d:\d\d)(?::(\d\d)(?:\.0+)?)?Z?)?$/.exec(text.trim());
  if (!m) return;
  const time = m[2] ? `T${m[2]}:${m[3] ?? '00'}` : '';
  const day = m[1]! + (time === 'T00:00:00' ? '' : time);
  return meant(day).kind === 'date' ? day : undefined;
}
/** A value as a person would type it, so that a text such as 0042 or 12 stays a text when it is written again. */
export function entered(kind: string, raw: string, day?: string): string {
  if (!raw) return '';
  if (kind === 'boolean') return /^(1|true)$/i.test(raw) ? 'TRUE' : 'FALSE';
  const known = kind === 'date' ? day || dayIn(raw) : undefined;
  if (known) return known;
  if (isLong(raw)) return "'" + raw;
  // A date that has no usual day, such as a time alone, is the number that the cell holds.
  if ((kind === 'number' || kind === 'date') && raw.trim() && Number.isFinite(Number(raw)))
    return meant(raw).kind === 'number' ? raw : rounded(raw);
  return raw.startsWith("'") || meant(raw).kind !== 'text' ? "'" + raw : raw;
}
export const plainValue = (value: string) => (value.startsWith("'") ? value.slice(1) : value);
/** Empty rows and columns at the end hold nothing that could be replaced. */
function trimmed(rows: string[][]) {
  const last = rows.findLastIndex((row) => row.some(Boolean));
  const width = Math.max(0, ...rows.map((row) => row.findLastIndex(Boolean) + 1));
  return rows.slice(0, last + 1).map((row) => row.slice(0, width));
}
/** The values of the chosen cells. Formulas are never replaced. A text file keeps a day in the form it is written in. */
export function valuesOf(cells: SheetValue[][], excel = true) {
  if (cells.some((row) => row.some(([, , formula]) => formula != null)))
    throw Error('These cells have formulas. Select only the cells that hold values, with their headings.');
  return trimmed(
    cells.map((row) =>
      row.map(([kind, raw, , day]) => entered(!excel && kind === 'date' && dayIn(raw) !== raw ? 'text' : kind, raw, day)),
    ),
  );
}
const list = (names: string[]) => names.slice(0, 5).join(', ') + (names.length > 5 ? ` and ${names.length - 5} more` : '');

/** An amount as a file with currencies gives it. */
const amount = (value: string) => {
  const found = /^([A-Z]{3}) (-?\d.*)$/.exec(value);
  return found && (/^-?\d+(\.\d+)?$/.test(found[2]!) || meant(found[2]!).kind === 'number') ? found : null;
};
/** Puts the columns of the new rows under the headings that are there. Their order in the answer does not matter. */
export function arrange(before: string[][], arrival: Arrival): { after: string[][]; unused: string[]; money: string[] } {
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
  // A column that holds only texts, such as codes, goes on holding texts. The same goes for numbers and for days, of
  // which some can be known only by their number.
  const holds = headings.map((_, c) => {
    const held = before
      .slice(1)
      .map((row) => row[c]!)
      .filter(Boolean)
      .map((value) => meant(value).kind);
    const first = held.includes('date') ? 'date' : held[0];
    return held.every((kind) => kind === first || (first === 'date' && kind === 'number')) ? first : undefined;
  });
  // The sheet holds the amount alone, and its cells show their own currency.
  const money: string[] = [];
  const amounts = headings.map((name, c) => {
    const found = holds[c] === 'number' ? data.map((row) => amount(row[from[c]!] ?? '')?.[1]).filter(Boolean) : [];
    if (new Set(found).size > 1)
      throw Error(`${name} has amounts in more than one currency. Nothing was changed. Use a file with one currency.`);
    if (found.length) money.push(`${name} (${found[0]})`);
    return found.length > 0;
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
      let value = row[source] ?? '',
        kind = arrival.kinds?.[r]?.[source];
      if (amounts[c]) [value, kind] = [amount(value)?.[2] ?? value, undefined];
      const day = holds[c] === 'date' && kind !== 'number' ? dayIn(value) : undefined;
      if (day) return day;
      // A long whole number is an ID more often than an amount, so none of its digits is lost.
      if (/^-?\d{16,}$/.test(value)) kind = 'text';
      else if (!kind && holds[c] === 'number' && /^-?\d+\.\d+$/.test(value)) kind = 'number';
      if (kind) return entered(kind === 'number' || kind === 'boolean' ? kind : 'text', value);
      if (holds[c] === 'text') return entered('text', value);
      return entered((holds[c] === 'number' ? meant : (text: string) => typed(text, true))(value).kind ?? 'text', value);
    }),
  );
  return {
    after: [before[0] ?? incoming.map((name) => entered('text', name)), ...rows],
    unused: incoming.filter((name) => !headings.includes(name)),
    money,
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
/** Only cells that differ are written, so the look and everything else stays. Rows that are gone become empty.
 * `shows` says whether a cell shows days already. Any other cell gets that look with its day. */
export function editsFor(
  before: string[][],
  after: string[][],
  at: { row: number; column: number },
  shows: (row: number, column: number) => boolean = () => true,
): Edit[] {
  return compareRows(before, after, Infinity).cells.map(({ row, column, after }) => {
    const edit = { row: at.row + row, column: at.column + column, ...meant(after ?? '') };
    return edit.kind === 'date' && !shows(row, column) ? { ...edit, style: { format: 'date' } } : edit;
  });
}
/** Cells that go below or beside the sheet as a block of texts, and those of them that such a block can't say. */
export function blockFor(
  after: string[][],
  at: { row: number; column: number },
  shows: (row: number, column: number) => boolean,
) {
  const edits: Edit[] = [];
  const lines = after.map((line, row) =>
    line.map((value, column) => {
      const edit = meant(value);
      const plain = typed(value, true).kind === edit.kind;
      const style = edit.kind === 'date' && !shows(row, column) ? { style: { format: 'date' as const } } : {};
      if (!plain || 'style' in style) edits.push({ row: at.row + row, column: at.column + column, ...edit, ...style });
      return plain ? value : '';
    }),
  );
  return { lines, edits };
}
export function cellsOf(at: { row: number; column: number }, rows: number, columns: number) {
  return `${columnName(at.column)}${at.row}:${columnName(at.column + columns - 1)}${at.row + rows - 1}`;
}

/** What a sheet remembers on this computer about where its rows come from. It holds no address and no secret. */
export interface SheetLink {
  key: string;
  cells: string;
  request?: { id: string; name: string; request: number; title: string };
  /** The rows of the sheet and a mark of the row below the cells, from the last refresh. */
  place?: Place;
}
export interface Place {
  rows: number;
  below: number;
}
/** A mark of a row. The result of a formula may change, so only its place counts. Saving writes TRUE as 1 and 5.10 as 5.1. */
export function markOf(cells: SheetValue[] = []) {
  const same = ([kind, raw, , day]: SheetValue) => {
    if (kind === 'boolean') return entered(kind, raw);
    return day || (kind === 'text' || !raw || !Number.isFinite(Number(raw)) ? raw : rounded(raw));
  };
  const text = cells.map((cell) => (cell[2] == null ? same(cell) : '=')).join('\u0000');
  let n = 0;
  if (/[^\u0000]/.test(text)) for (const c of text) n = (Math.imul(n, 31) + c.codePointAt(0)! + 1) >>> 0;
  return n;
}
/** Whether the cells still hold the same rows. Rows that came or went would send values into the wrong ones.
 * Where the cells reached the end of the sheet and still do, there is nothing else they could have moved to. */
export function sameRows(then: Place, now: Place, last: number) {
  return then.below === now.below && (then.rows === now.rows || (then.rows <= last && now.rows <= last));
}
const text = (value: unknown, most: number): value is string =>
  typeof value === 'string' && !!value && value.length <= most && !/[\p{Cc}\p{Cs}]/u.test(value);
/** The kept links by the name of their sheet. Anything that does not look like one is left out. */
export function readLinks(kept: unknown): Record<string, SheetLink> {
  if (!kept || typeof kept !== 'object') return {};
  return Object.fromEntries(
    Object.entries(kept as Record<string, SheetLink | null>).flatMap(([sheet, link]) => {
      if (!link || !text(link.key, 64) || !text(link.cells, 40)) return [];
      const { key, cells, request: r, place: p } = link;
      const good =
        r && text(r.id, 64) && text(r.name, 1024) && text(r.title, 1024) && Number.isSafeInteger(r.request) && r.request > 0;
      const placed = p && [p.rows, p.below].every((n) => Number.isSafeInteger(n) && n >= 0);
      const place = placed ? { place: { rows: p.rows, below: p.below } } : {};
      return [[sheet, { key, cells, ...(good ? { request: r } : {}), ...place }]];
    }),
  );
}
