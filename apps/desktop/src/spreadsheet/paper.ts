import { columnName } from '@/components/grid/grid';
import type { SheetLook } from '@/bindings/SheetLook';
import { drawn } from './highlight';
import { beneath, tint, type Aside, type Page, type Tone } from './aside';
import type { Style } from './edit';
import { isBox } from './ticks';
import type { PrintData } from './pages';

export type Scope = 'selection' | 'sheet' | 'area' | 'file';
/** One sheet with the settings of its page. */
export interface PaperSheet {
  data: PrintData;
  page: Page | null | undefined;
}
interface Row {
  row: number;
  source: number;
  values: string[];
  styles: [string, number, boolean?][];
  extra?: Record<number, Style>;
  tones?: Record<number, Tone>;
  /** The colours of a table, which lie under those of the cell. */
  under?: Record<number, Tone>;
  remarks?: Record<number, string>;
}
/** What has to be known of a sheet before its cells are read. Places are those on the screen. */
export interface Source {
  file: string;
  name: string;
  rows: number;
  columns: number;
  /** The heading row on the screen, or zero. */
  heading: number;
  frozen: { rows: number; columns: number };
  widths: number[];
  sourceColumns: number[];
  looks: SheetLook[];
  aside?: Aside | null;
  /** The person has not saved it yet, so its letters are those of the screen. */
  fresh: boolean;
}
type Ask = <T>(name: string, params?: Record<string, unknown>) => Promise<T | undefined>;
type Range = { firstRow: number; firstColumn: number; lastRow: number; lastColumn: number };
const sequence = (from: number, n: number) => Array.from({ length: Math.max(0, n) }, (_, i) => from + i);
export const MOST = 50_000;

/** Reads the cells to print. Hidden rows are left out, so a row never stands further down than its own number. */
export async function readPaper(ask: Ask, m: Source, scope: Scope, selected?: Range, most = MOST): Promise<PrintData> {
  const a = scope === 'area' ? m.aside?.page?.area : undefined;
  const end = scope === 'selection' ? undefined : await ask<{ row: number; column: number }>('position', { end: true });
  if (end && !end.row) throw Error('This sheet is empty.');
  const whole = { firstRow: 1, firstColumn: 1, lastRow: end?.row ?? m.rows, lastColumn: end?.column ?? m.columns };
  const area =
    scope === 'selection' && selected
      ? { ...selected }
      : a
        ? { ...whole, lastRow: Math.min(m.rows, a[2]), lastColumn: m.columns }
        : whole;
  const inside = sequence(area.firstColumn, area.lastColumn - area.firstColumn + 1).filter(
    (c) => !a || (m.sourceColumns[c - 1]! >= a[1] && m.sourceColumns[c - 1]! <= a[3]),
  );
  // The repeated columns come first, also when the selection starts beside them.
  const page = m.aside?.page;
  const between = (span: readonly [number, number] | null | undefined, n: number) => !!span && n >= span[0] && n <= span[1];
  const side: [number, number] = page?.titleColumns ?? [1, Math.max(1, m.frozen.columns)];
  const beside = sequence(1, Math.min(area.firstColumn - 1, 512)).filter((c) => between(side, m.sourceColumns[c - 1]!));
  const columns = [...beside.slice(0, 20), ...inside];
  const count = area.lastRow - area.firstRow + 1;
  if (!inside.length || columns.length > 256 || count * columns.length > most)
    throw Error('Choose a smaller selection with up to 50,000 cells and 256 columns.');
  const get = async (list: number[]) => {
    const block = await ask<{ data: Row[] }>('window', { copy: true, remarks: true, rows: list, columns });
    if (block?.data.length !== list.length) throw Error('The cells changed meanwhile. Try again.');
    return block.data;
  };
  const size = Math.max(1, Math.min(256, Math.floor(8192 / columns.length)));
  // The heading comes first, also when the selection starts below it.
  const fixed = page?.titleRows ?? (m.frozen.rows ? ([1, m.frozen.rows] as const) : undefined);
  const heads = (row: Row) =>
    fixed ? between([fixed[0], Math.min(fixed[1], fixed[0] + 19)], row.source) : row.row === m.heading;
  const rows: Row[] = [];
  const above = Math.min(area.firstRow - 1, fixed?.[1] ?? m.heading, 512);
  if (above > 0) rows.push(...(await get(sequence(1, above))).filter(heads));
  let bytes = 0;
  for (let i = 0; i < count; i += size)
    for (const row of await get(sequence(area.firstRow + i, Math.min(size, count - i)))) {
      if (a && (row.source < a[0] || row.source > a[2])) continue;
      for (const text of row.values) bytes += text.length;
      for (const text of Object.values(row.remarks ?? {})) bytes += text.length;
      if (bytes > 4_000_000) throw Error('Choose a smaller selection.');
      rows.push(row);
    }
  const sources = columns.map((c) => m.sourceColumns[c - 1]!);
  return {
    file: m.file,
    sheet: m.name,
    most: 0,
    rows: rows.map((row) => ({
      source: row.source,
      cells: columns.map((c, i) => ({
        text: isBox(m.looks, row, i, c) ? (row.values[i] === 'TRUE' ? '☑' : '☐') : (row.values[i] ?? ''),
        style: look(m, row, i, c),
      })),
    })),
    columns: columns.map((c, i) => ({ source: sources[i]!, width: m.widths[c - 1] || 120 })),
    titleRows: rows.flatMap((row, i) => (heads(row) ? [i] : [])),
    titleColumns: sources.flatMap((n, i) => (between(side, n) ? [i] : [])).slice(0, 20),
    remarks: rows.flatMap((row) =>
      columns.flatMap((c, i) => (row.remarks?.[c] ? [{ at: columnName(sources[i]!) + row.source, text: row.remarks[c] }] : [])),
    ),
  };
}
/** The look of a cell on white paper. */
function look(m: Source, row: Row, i: number, c: number) {
  const [kind, index] = row.styles[i] ?? ['text', -1];
  const own = row.extra?.[c];
  const design = tint(beneath(drawn(m.looks[index], own), row.under?.[c], own?.colour), row.tones?.[c]);
  const { align } = design;
  return {
    textAlign: align === 'left' || align === 'right' || align === 'center' ? align : kind === 'number' ? 'right' : 'left',
    ...(design.pixels && !m.fresh ? { fontSize: design.pixels + 'px', lineHeight: '1.35' } : {}),
    ...(design.font && !m.fresh ? { fontFamily: '"' + design.font.replace(/["\\]/g, '') + '", sans-serif' } : {}),
    ...(design.bold || row.row === m.heading ? { fontWeight: '600' } : {}),
    ...(design.italic ? { fontStyle: 'italic' } : {}),
    ...(design.line ? { textDecorationLine: design.line } : {}),
    ...(design.fill ? { backgroundColor: design.fill } : {}),
    ...(design.colour ? { color: design.colour } : {}),
    ...(design.place ? { verticalAlign: design.place === 'start' ? 'top' : 'bottom' } : {}),
    ...design.images,
  } as Partial<Record<string, string>>;
}
