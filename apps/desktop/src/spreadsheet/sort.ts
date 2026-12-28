import { dayKey, numberValue } from './filter';
import type { SheetView } from './view';

const words = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });
export function sortRows(view: SheetView, rows: number[], column: number, descending: boolean) {
  const order = view.table?.dateConvention ?? view.sheet.dateConvention;
  // Read once per row. Equal values retain source order in either direction.
  const values = rows.map((row) => {
    const cell = view.cell(row, column);
    const text = cell?.text.trim() ?? '';
    const date = dayKey(cell, order);
    const amount = date ? null : numberValue(cell?.raw ?? '');
    const group = !text ? 3 : date ? 1 : amount !== null ? 0 : 2;
    return { row, group, text: date || text, amount };
  });
  values.sort((a, b) => {
    if (a.group !== b.group) return a.group - b.group;
    const cmp =
      a.amount !== null && b.amount !== null
        ? a.amount > b.amount
          ? 1
          : a.amount < b.amount
            ? -1
            : 0
        : words.compare(a.text, b.text);
    return descending ? -cmp : cmp;
  });
  return values.map((v) => v.row);
}
