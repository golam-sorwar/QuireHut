import type { DataTable } from '@/bindings/DataTable';
import type { SheetView } from './view';
import type { TransformStep } from '@/lib/data';

export const actions = {
  'remove-duplicates': 'Remove duplicates',
  'split-column': 'Split a column',
  'merge-columns': 'Join columns',
  'normalize-date': 'Fix dates',
  'normalize-phone': 'Fix phone numbers',
  'find-replace': 'Find and replace',
  spaces: 'Remove extra spaces',
};
export interface Draft {
  op: keyof typeof actions;
  column: string;
  second: string;
  target: string;
  split: string;
  delimiter: string;
  separator: string;
  find: string;
  replace: string;
  caseSensitive: boolean;
  date: string;
  country: string;
  keepLast: boolean;
}

const spaces = '^ +| +$|( ) +';
export function actionSteps(draft: Draft): TransformStep[] {
  const { op, column } = draft;
  if (!column) throw Error('Choose a column.');
  switch (op) {
    case 'remove-duplicates':
      return [{ op, columns: [column], keepLast: draft.keepLast }];
    case 'split-column': {
      const into = draft.split.split(',').map((s) => s.trim());
      if (!draft.delimiter || into.length < 2 || into.some((s) => !s) || new Set(into).size !== into.length)
        throw Error('Choose a separator and at least two different column names.');
      return [{ op, column, delimiter: draft.delimiter, into }];
    }
    case 'merge-columns': {
      if (!draft.target.trim() || !draft.second || draft.second === column)
        throw Error('Choose two different columns and name the result.');
      return [{ op, columns: [column, draft.second], separator: draft.separator, into: draft.target.trim() }];
    }
    case 'normalize-date':
      return [{ op, column, inputConvention: draft.date }];
    case 'normalize-phone': {
      if (!/^\+?[0-9]{1,3}$/.test(draft.country.trim())) throw Error('Enter a country code such as +353.');
      return [{ op, column, defaultCountryCode: draft.country.trim() }];
    }
    case 'find-replace': {
      if (!draft.find) throw Error('Enter the text to find.');
      return [{ op, column, find: draft.find, replace: draft.replace, caseSensitive: draft.caseSensitive, regex: false }];
    }
    // Unmatched captures expand to empty text in the existing regex transform.
    case 'spaces':
      return [{ op: 'find-replace', column, find: spaces, replace: '$1', caseSensitive: true, regex: true }];
  }
}
export function label(step: TransformStep) {
  if (step.op === 'find-replace' && step.regex && step.find === spaces && step.replace === '$1') return actions.spaces;
  switch (step.op) {
    case 'sort':
      return 'Sort';
    case 'filter':
      return 'Filter';
    case 'join':
      return 'Join tables';
    case 'append':
      return 'Append rows';
    default:
      return actions[step.op];
  }
}

/** Preserve steps with options the simple field editor cannot represent. */
export function editFields(step: TransformStep): Partial<Draft> | undefined {
  switch (step.op) {
    case 'remove-duplicates':
      return step.columns.length === 1 ? { op: step.op, column: step.columns[0], keepLast: step.keepLast } : undefined;
    case 'merge-columns':
      return step.columns.length === 2
        ? { op: step.op, column: step.columns[0], second: step.columns[1], target: step.into, separator: step.separator }
        : undefined;
    case 'split-column':
      return step.into.some((n) => n.includes(','))
        ? undefined
        : { op: step.op, column: step.column, split: step.into.join(', '), delimiter: step.delimiter };
    case 'normalize-date':
      return { op: step.op, column: step.column, date: step.inputConvention };
    case 'normalize-phone':
      return { op: step.op, column: step.column, country: step.defaultCountryCode };
    case 'find-replace':
      if (!step.column) return;
      if (step.regex) return step.find === spaces && step.replace === '$1' ? { op: 'spaces', column: step.column } : undefined;
      return { op: step.op, column: step.column, find: step.find, replace: step.replace, caseSensitive: step.caseSensitive };
  }
}
// Compare by physical row, even when the visible rows were filtered or sorted.
// For columns about to be added, highlight their inputs in the existing grid.
export function changes(before: DataTable, after: DataTable, steps: TransformStep[], columns: number[]) {
  const next = new Map(after.rows.map((r, i) => [r.sourceRow, i]));
  const moved = steps.some((s) => s.op === 'sort');
  const inputs = new Set<string>();
  for (const step of steps) {
    if (step.op === 'split-column') inputs.add(step.column);
    if (step.op === 'merge-columns') step.columns.forEach((c) => inputs.add(c));
  }
  const source = before.headers.flatMap((name, i) => (inputs.has(name) ? [i] : []));
  const rows = new Map<number, number>();
  let count = 0;
  let example: { row: number; from: string; to: string } | undefined;
  before.rows.forEach((row, i) => {
    const id = row.sourceRow;
    const at = next.get(id);
    const following = at === undefined ? undefined : after.rows[at];
    if (!following || (moved && i !== at)) {
      count++;
      rows.set(id, -1);
      example ??= { row: id, from: row.cells[0] ?? '', to: following ? 'Moved' : 'Removed' };
      return;
    }
    let changed = following.cells.findIndex((value, j) => value !== row.cells[j]);
    if (changed === -1 && following.cells.length < row.cells.length) changed = following.cells.length;
    if (changed >= 0) {
      count++;
      rows.set(id, i);
      example ??= { row: id, from: row.cells[changed] ?? row.cells[source[0] ?? 0] ?? '', to: following.cells[changed] ?? '' };
    }
  });
  const indexes = new Map(columns.map((c, i) => [c, i]));
  function mark(row: number, column: number) {
    const i = rows.get(row),
      j = indexes.get(column);
    if (i === undefined || j === undefined) return false;
    if (i === -1) return true;
    const old = before.rows[i]!.cells,
      updated = after.rows[next.get(row)!]!.cells;
    return old[j] !== updated[j] || (source.includes(j) && updated.slice(old.length).some(Boolean));
  }
  function preview(row: number, column: number) {
    const i = rows.get(row),
      j = indexes.get(column);
    if (i === undefined || j === undefined) return;
    if (i === -1) return next.has(row) ? 'Moved' : 'Removed';
    const old = before.rows[i]!.cells,
      updated = after.rows[next.get(row)!]!.cells;
    if (old[j] === updated[j] && source.includes(j)) return updated.slice(old.length).join(' · ');
    return updated[j] ?? 'Removed';
  }
  if (after.rows.length > before.rows.length || steps.some((step) => step.op === 'remove-duplicates' || step.op === 'filter')) {
    const previous = new Set(before.rows.map((r) => r.sourceRow));
    for (const item of after.rows) if (!previous.has(item.sourceRow)) count++;
  }
  return { count, example, mark, preview };
}

// Recreating the sheet screen must keep its working copy until the workbook is closed.
interface History {
  original: DataTable;
  table: DataTable | null;
  steps: TransformStep[];
  disabled: Set<TransformStep>;
}
const books = new WeakMap<SheetView['book'], Map<string, History>>();
export function history(view: SheetView) {
  let sheets = books.get(view.book);
  if (!sheets) {
    sheets = new Map();
    books.set(view.book, sheets);
  }
  return sheets;
}
