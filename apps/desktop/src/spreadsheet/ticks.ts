import type { SheetLook } from '@/bindings/SheetLook';
import type { Edit, Style } from './edit';

/** What the worker says about a row: how each cell looks, and its kind, value and formula. */
export interface Answered {
  styles: [string, number, boolean?][];
  extra?: Record<number, Style>;
  cells?: [string, string, string | null][];
}
const drawnAsBox = (looks: SheetLook[], row: Answered, i: number, column: number) => {
  const own = row.extra?.[column];
  return own?.tick ?? (own?.reset ? false : !!looks[row.styles[i]?.[1] ?? -1]?.tick);
};
/** Whether a yes or no is shown as a tick box. Other values stay as they are. */
export const isBox = (looks: SheetLook[], row: Answered, i: number, column: number) =>
  row.styles[i]?.[0] === 'boolean' && drawnAsBox(looks, row, i, column);

interface Area {
  firstRow: number;
  /** The columns of the grid that `rows` has, in this order. */
  columns: number[];
}
function each(area: Area, rows: Answered[], fn: (row: Answered, i: number, at: { row: number; column: number }) => Edit | null) {
  return rows.flatMap((row, n) => area.columns.flatMap((column, i) => fn(row, i, { row: area.firstRow + n, column }) ?? []));
}
/** Ticks the boxes among the cells, or clears them when all are ticked. Formulas decide for themselves. */
export function toggled(looks: SheetLook[], area: Area, rows: Answered[]): Edit[] {
  const open = each(area, rows, (row, i, at) => {
    const [, raw, formula] = row.cells?.[i] ?? [];
    return isBox(looks, row, i, at.column) && !formula ? { ...at, kind: 'boolean', value: isTrue(raw) ? 'TRUE' : 'FALSE' } : null;
  });
  const value = open.every((e) => e.value === 'TRUE') ? 'FALSE' : 'TRUE';
  return open.filter((e) => e.value !== value).map((e) => ({ ...e, value }));
}
const isTrue = (raw = '') => /^(1|true)$/i.test(raw);
/** Makes tick boxes of the cells, or shows their values again when all of them are boxes. Empty cells begin without a tick. */
export function boxes(looks: SheetLook[], area: Area, rows: Answered[]): { edits: Edit[]; others: number; off: boolean } {
  const all = each(area, rows, (row, i, at) => (isBox(looks, row, i, at.column) ? null : at));
  if (!all.length) return { edits: each(area, rows, (_, __, at) => ({ ...at, style: { tick: false } })), others: 0, off: true };
  let others = 0;
  const edits = each(area, rows, (row, i, at): Edit => {
    const [kind, raw, formula] = row.cells?.[i] ?? ['text', '', null];
    const style = { tick: true };
    if (!raw && !formula) return { ...at, kind: 'boolean', value: 'FALSE', style };
    if (kind !== 'boolean') others++;
    return { ...at, style };
  });
  return { edits, others, off: false };
}
