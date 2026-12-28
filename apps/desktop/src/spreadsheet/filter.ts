import type { SheetView } from './view';
import type { SheetCell } from '@/bindings/SheetCell';
import { readAmount } from '@/lib/amounts';

export interface Condition {
  op: 'value' | 'contains' | 'larger' | 'smaller' | 'dates' | 'empty';
  value: string;
  end: string;
}

interface Filters {
  active: Map<number, Condition>;
  sorting: { column: number; descending: boolean } | null;
}
// The same workbook may be open in two tabs with different views.
const filters = new WeakMap<SheetView['book'], Map<string, Filters>>();
export function forSheet(view: SheetView) {
  let book = filters.get(view.book);
  if (!book) {
    book = new Map();
    filters.set(view.book, book);
  }
  let state = book.get(view.sheet.name);
  if (!state) {
    state = { active: new Map(), sorting: null };
    book.set(view.sheet.name, state);
  }
  return state;
}
export function numberValue(raw: string) {
  return raw.length > 128 ? null : (readAmount(raw)?.value ?? null);
}

/** Use the import's date convention. A calendar day has no time zone. */
export function dayKey(cell: SheetCell | undefined, order: string) {
  if (!cell) return '';
  const text = cell.raw.trim();
  if (cell.kind === 'date' && (order === '1900' || order === '1904') && /^\d{1,7}(?:\.\d+)?$/.test(text)) {
    const serial = Math.floor(Number(text));
    if (order === '1900' && serial === 60) return '';
    // Excel's original calendar counts a nonexistent 29 February 1900.
    const epoch = order === '1904' ? Date.UTC(1904, 0, 1) : Date.UTC(1899, 11, serial > 60 ? 30 : 31);
    return new Date(epoch + serial * 86400000).toISOString().slice(0, 10);
  }
  const iso = /^(\d{4})[-/.](\d{1,2})[-/.](\d{1,2})(?:[T ]\d\d?:\d\d.*)?$/.exec(text);
  let y, m, d;
  if (iso) [, y, m, d] = iso;
  else {
    const local = /^(\d{1,2})[-/.](\d{1,2})[-/.](\d{4})$/.exec(text);
    if (!local || !['mdy', 'dmy'].includes(order)) return '';
    [, m, d, y] = local;
    if (order === 'dmy') [d, m] = [m, d];
  }
  const date = new Date(Date.UTC(Number(y), Number(m) - 1, Number(d)));
  if (date.getUTCFullYear() !== Number(y) || date.getUTCMonth() + 1 !== Number(m) || date.getUTCDate() !== Number(d)) return '';
  return date.toISOString().slice(0, 10);
}
export function keep(cell: SheetCell | undefined, condition: Condition, order: string) {
  const text = cell?.text ?? '';
  const { op, value, end } = condition;
  switch (op) {
    case 'value':
      return text === value;
    case 'empty':
      return !text.trim();
    case 'contains':
      return text.toLowerCase().includes(value.toLowerCase());
    case 'dates': {
      const day = dayKey(cell, order);
      return !!day && day >= value && day <= end;
    }
    default: {
      const left = numberValue(cell?.raw ?? ''),
        right = numberValue(value);
      return left !== null && right !== null && (op === 'larger' ? left > right : left < right);
    }
  }
}
