import { computed, shallowReactive } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { WorkbookSummary } from '@/bindings/WorkbookSummary';
import type { SheetContent } from '@/bindings/SheetContent';
import type { SheetInfo } from '@/bindings/SheetInfo';
import type { SheetCell } from '@/bindings/SheetCell';
import type { DataTable } from '@/bindings/DataTable';
import type { WorkAction } from '@/components/work/action';
import type WorkGrid from '@/components/grid/WorkGrid.vue';
import { columnName, type GridRange } from '@/components/grid/grid';
import { readAmount, formatAmount } from '@/lib/amounts';
import { FIT_ROW_LIMIT, MIN_COLUMN_WIDTH, fit } from './presentation';
import { columnsAfter, ROOM, rowsAfter, type After } from './room';

export interface Position {
  selection: GridRange;
  heading: number;
  zoom: number;
  confirmed: boolean;
}

export type Panel = 'read' | 'find' | 'filter' | 'clean' | 'save' | 'range' | 'summary' | 'chart' | 'highlight';

/** Only the grid uses view positions. All row and column lists contain one-based source indices. */
export interface SheetView extends Position {
  id: string;
  file: OpenedFile | null;
  book: WorkbookSummary;
  sheet: SheetContent;
  grid: InstanceType<typeof WorkGrid> | null;
  panel: Panel | null;
  readonly rows: number[];
  readonly allRows: number[];
  readonly columns: number[];
  readonly widths: number[];
  filter: { label: string; clear: () => void } | null;
  sort: { label: string; clear: () => void } | null;
  order: number[] | null;
  table: DataTable | null;
  compare: DataTable | null;
  partner: { file: OpenedFile; table: DataTable } | null;
  mark: ((row: number, column: number) => boolean) | null;
  preview: ((row: number, column: number) => string | undefined) | null;
  menu: WorkAction[];
  copy: (() => void) | null;
  extraRows: number;
  extraColumns: number;
  extend: (row: number, column: number) => void;
  /** The empty rows and columns after the last ones, by their numbers in the file. A filtered or sorted view has none. */
  readonly room: { rows: number[]; columns: number[] };
  readonly after: After | undefined;
  /** How far the person went past the data. The empty rows and columns reach at least that far. */
  asked: { rows: number; columns: number };
  changedCells?: () => Iterable<{ edit: { row: number; column: number }; cell: SheetCell }>;
  protectedEdits?: () => boolean;
  customReading?: boolean;
  cell: (row: number, column: number) => SheetCell | undefined;
  text: (row: number, column: number) => string;
}

function visible(count: number, hidden: number[]) {
  const skip = new Set(hidden);
  const result: number[] = [];
  for (let n = 1; n <= count; n++) if (!skip.has(n)) result.push(n);
  return result;
}

/** Keep the original table's row numbers when data is pasted or formatting is too large. */
export function plainSheet(table: DataTable, name: string, heading = 1): SheetContent {
  return {
    name,
    heading,
    rows: [],
    merged: [],
    hiddenColumns: [],
    hiddenRows: [],
    frozenColumns: 0,
    frozenRows: 0,
    widths: [],
    looks: [],
    delimiter: table.delimiter,
    encoding: table.encoding,
    dateConvention: table.dateConvention,
    notices: table.warnings.map((w) => w.detail),
  };
}

function tableCell(
  table: DataTable,
  index: Map<number, number>,
  heading: number,
  row: number,
  column: number,
  at: number | undefined,
): SheetCell | undefined {
  if (at === undefined) return;
  const data = table.rows[index.get(row) ?? -1];
  const text = (row === heading ? table.headers : data?.cells)?.[at];
  if (text === undefined) return;
  const inferred = table.columns[at]?.inferred;
  const kind = row !== heading && (inferred === 'number' || inferred === 'decimal') ? 'number' : 'text';
  return {
    column,
    text,
    raw: text,
    kind,
    formula: data?.formulas?.[at] ?? null,
    look: 0,
    doubtful: data?.doubtful?.includes(at) ?? false,
  };
}

export function sheetView(
  id: string,
  file: OpenedFile | null,
  book: WorkbookSummary,
  info: SheetInfo,
  sheet: SheetContent,
  position?: Position,
  table: DataTable | null = null,
): SheetView {
  // Index the sparse rows once. Expanding every blank in a large sheet can require more memory than the source.
  const original = new Map(sheet.rows.map((r) => [r.row, r.cells]));
  const rowIndex = computed(() => new Map(view.table?.rows.map((r, i) => [r.sourceRow, i])));
  const lastRow = sheet.delimiter ? (sheet.rows.at(-1)?.row ?? 0) : info.rows;
  const allRows = computed(() => {
    if (view.table) return [view.heading, ...rowIndex.value.keys()];
    // A quoted field may span several physical lines. Keep their source numbers,
    // but do not count continuation lines as empty records.
    const rows = view.sheet.delimiter ? view.sheet.rows.map((row) => row.row) : visible(info.rows, view.sheet.hiddenRows);
    for (let i = 1; i <= view.extraRows; i++) rows.push(lastRow + i);
    return rows;
  });
  // Cleaning packs only visible columns into the table. Preserve the physical
  // numbers used by filters, sorting and selections, then append new columns.
  const sourceColumns = computed(() => visible(info.columns, view.sheet.hiddenColumns));
  const added = (count: number) => {
    const list = Array.from({ length: count }, (_, i) => info.columns + i + 1);
    return list.filter((c) => !view.sheet.hiddenColumns.includes(c));
  };
  const columns = computed(() => {
    if (!view.table) return view.extraColumns ? [...sourceColumns.value, ...added(view.extraColumns)] : sourceColumns.value;
    const count = view.table.headers.length;
    const result = sourceColumns.value.slice(0, count);
    for (let column = info.columns + 1; result.length < count; column++) result.push(column);
    return result;
  });
  const baseCell = (row: number, column: number) => {
    if (view.table) return tableCell(view.table, rowIndex.value, view.heading, row, column, columnIndex.value.get(column));
    const cells = original.get(row);
    if (!cells) return;
    if (cells[column - 1]?.column === column) return cells[column - 1];
    let lo = 0,
      hi = cells.length;
    while (lo < hi) {
      const index = Math.floor((lo + hi) / 2);
      const item = cells[index]!;
      if (item.column === column) return item;
      if (item.column < column) lo = index + 1;
      else hi = index;
    }
    return;
  };
  const after = computed((): After | undefined => {
    if (view.order || view.table) return;
    const hidden = view.sheet.hiddenColumns.map((c): [number, number] => [c, c]);
    return { row: lastRow + view.extraRows + 1, column: info.columns + view.extraColumns + 1, hidden };
  });
  const room = computed(() => {
    const next = after.value;
    if (!next) return { rows: [], columns: [] };
    const count = rowsAfter(next, Math.max(ROOM.rows, view.asked.rows - allRows.value.length));
    return {
      rows: Array.from({ length: count }, (_, i) => next.row + i),
      columns: columnsAfter(next, Math.max(ROOM.columns, view.asked.columns - columns.value.length)),
    };
  });
  const columnIndex = computed(() => new Map(columns.value.map((column, i) => [column, i])));
  const widths = computed(() => {
    const cols = columns.value;
    const missing = cols.some((c) => {
      const w = view.sheet.widths[c - 1];
      return w == null || !Number.isFinite(w) || w <= 0;
    });
    if (!missing) return cols.map((c) => view.sheet.widths[c - 1]!);
    const list = allRows.value;
    const headAt = list.indexOf(view.heading);
    const sampleIds =
      headAt === -1
        ? list.slice(0, FIT_ROW_LIMIT)
        : [list[headAt]!, ...list.slice(0, headAt), ...list.slice(headAt + 1)].slice(0, FIT_ROW_LIMIT);
    const sample = sampleIds.map((r) => cols.map((c) => baseCell(r, c)?.text ?? ''));
    const fitted = fit(sample);
    return cols.map((c, i) => {
      const w = view.sheet.widths[c - 1];
      if (w != null && Number.isFinite(w) && w > 0) return w;
      const hasData = sample.some((row) => row[i] !== '');
      if (!hasData) return 120;
      return fitted[i] ?? MIN_COLUMN_WIDTH;
    });
  });
  const view: SheetView = shallowReactive<SheetView>({
    id,
    file,
    book,
    sheet,
    grid: null,
    extraRows: 0,
    extraColumns: 0,
    asked: { rows: 0, columns: 0 },
    extend(row, column) {
      const rows = Math.max(view.extraRows, row - lastRow),
        columns = Math.max(view.extraColumns, column - info.columns);
      if (rows > 10000 || columns > 1024 || row > 1048576 || column > 16384) throw Error('Choose a smaller area to extend.');
      view.extraRows = rows;
      view.extraColumns = columns;
    },
    table,
    compare: null,
    partner: null,
    filter: null,
    sort: null,
    order: null,
    menu: [],
    copy: null,
    mark: null,
    preview: null,
    panel: null,
    selection: { firstRow: 1, firstColumn: 1, lastRow: 1, lastColumn: 1 },
    heading: sheet.heading,
    zoom: 100,
    confirmed: sheet.heading <= 1,
    ...position,
    get allRows() {
      return allRows.value;
    },
    get rows() {
      return view.order ?? allRows.value;
    },
    get columns() {
      return columns.value;
    },
    get widths() {
      return widths.value;
    },
    get room() {
      return room.value;
    },
    get after() {
      return after.value;
    },
    cell(row, column) {
      return baseCell(row, column);
    },
    text(row, column) {
      return view.cell(row, column)?.text ?? '';
    },
  });
  return view;
}

export function address(view: SheetView, row: number, column: number) {
  return columnName(columnOf(view, column) ?? 1) + (rowOf(view, row) ?? 1);
}
/** The row and column of the file at a place in the grid, also after the last ones. */
export const rowOf = (view: SheetView, row: number) => view.rows[row - 1] ?? view.room.rows[row - 1 - view.rows.length];
export const columnOf = (view: SheetView, column: number) =>
  view.columns[column - 1] ?? view.room.columns[column - 1 - view.columns.length];

/** The place in the grid of a row of the file, or 0 for one that is not shown. */
export function placeOf(view: SheetView, source: number) {
  const at = view.rows.indexOf(source) + 1;
  return at || !view.after || source < view.after.row ? at : view.rows.length + source - view.after.row + 1;
}

/** Count data rows below the heading that hold at least one non-empty value. */
export function usedRows(view: SheetView, visibleOnly = false) {
  const rowList = visibleOnly ? view.rows : view.allRows;
  if (view.table) {
    const allowed = new Set(rowList.filter((r) => r > view.heading));
    let count = 0;
    for (const row of view.table.rows) {
      if (!allowed.has(row.sourceRow)) continue;
      if (row.cells.some((c) => c !== '')) count++;
    }
    return count;
  }
  const allowed = new Set(rowList.filter((r) => r > view.heading));
  if (!allowed.size) return 0;
  const cols = new Set(view.columns);
  const nonEmpty = new Set<number>();
  const overridden = new Set<string>();
  for (const { edit, cell } of view.changedCells?.() ?? []) {
    if (!allowed.has(edit.row) || !cols.has(edit.column)) continue;
    overridden.add(edit.row + ',' + edit.column);
    if (cell.text !== '') nonEmpty.add(edit.row);
  }
  for (const line of view.sheet.rows) {
    if (!allowed.has(line.row) || nonEmpty.has(line.row)) continue;
    for (const cell of line.cells) {
      if (!cols.has(cell.column) || overridden.has(line.row + ',' + cell.column)) continue;
      if (cell.text !== '') {
        nonEmpty.add(line.row);
        break;
      }
    }
  }
  return nonEmpty.size;
}

function* selectedCells(view: SheetView) {
  const { firstRow, lastRow, firstColumn, lastColumn } = view.selection;
  // A few nonempty cells can be millions of positions apart. Read the stored cells
  // for broad ranges, but use indexed lookups for the usual single-cell selection.
  if (!view.table && (lastRow - firstRow + 1) * (lastColumn - firstColumn + 1) > 1024) {
    const rows = new Set(view.rows.slice(firstRow - 1, lastRow));
    const columns = new Set(view.columns.slice(firstColumn - 1, lastColumn));
    const changed = new Set<string>();
    for (const { edit, cell } of view.changedCells?.() ?? []) {
      if (rows.has(edit.row) && columns.has(edit.column)) {
        changed.add(edit.row + ',' + edit.column);
        yield cell;
      }
    }
    for (const line of view.sheet.rows) {
      if (!rows.has(line.row)) continue;
      for (const value of line.cells) if (columns.has(value.column) && !changed.has(line.row + ',' + value.column)) yield value;
    }
    return;
  }
  for (let r = firstRow; r <= lastRow; r++) {
    const row = view.rows[r - 1];
    if (!row) continue;
    for (let c = firstColumn; c <= lastColumn; c++) {
      const column = view.columns[c - 1];
      if (column) yield view.cell(row, column);
    }
  }
}

export function totals(view: SheetView) {
  let count = 0,
    numbers = 0,
    sum = 0n,
    exact = true;
  for (const value of selectedCells(view)) {
    if (!value?.text) continue;
    count++;
    if (value.kind !== 'number') continue;
    const amount = value.raw.length <= 128 ? readAmount(value.raw) : null;
    if (!amount || amount.currency) {
      exact = false;
      continue;
    }
    sum += amount.value;
    numbers++;
  }
  if (!numbers || !exact) return { count };
  const half = BigInt(Math.floor(numbers / 2)) * (sum < 0n ? -1n : 1n);
  return { count, sum: formatAmount(sum), average: formatAmount((sum + half) / BigInt(numbers)) };
}
