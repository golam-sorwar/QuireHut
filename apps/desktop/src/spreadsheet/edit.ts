import type { StyleOf } from './borders';
import { shallowRef, ref } from 'vue';
import type { SheetCell } from '@/bindings/SheetCell';
import type { GridRange } from '@/components/grid/grid';
import { columnName } from '@/components/grid/grid';
import { call } from '@/lib/bridge';
import { defaultImportOptions } from '@/lib/data';
import { appearance, contrast, highlights, type Highlight } from './highlight';
import { columnOf, rowOf, type SheetView } from './view';

export type LayoutStep =
  | { op: 'insertRow'; at: number }
  | { op: 'deleteRow'; at: number }
  | { op: 'moveRow'; at: number; to: number }
  | { op: 'insertColumn'; at: number }
  | { op: 'deleteColumn'; at: number }
  | { op: 'moveColumn'; at: number; to: number }
  | { op: 'hideRow'; at: number }
  | { op: 'unhideRow'; at?: number }
  | { op: 'hideColumn'; at: number }
  | { op: 'unhideColumn'; at?: number }
  | { op: 'merge'; firstRow: number; lastRow: number; firstColumn: number; lastColumn: number }
  | { op: 'unmerge'; firstRow: number; lastRow: number; firstColumn: number; lastColumn: number }
  | { op: 'freeze'; rows: number; columns: number }
  | { op: 'unfreeze' }
  | {
      op: 'colourRule';
      firstRow: number;
      lastRow: number;
      firstColumn: number;
      lastColumn: number;
      kind: 'greater' | 'less' | 'contains';
      value: string;
      fill: string;
    }
  | { op: 'choiceList'; firstRow: number; lastRow: number; firstColumn: number; lastColumn: number; values: string[] }
  | { op: 'addSheet'; name: string }
  | { op: 'copySheet'; name: string }
  | { op: 'renameSheet'; name: string }
  | { op: 'deleteSheet' }
  | { op: 'moveSheet'; at: number }
  | { op: 'hideSheet'; name?: string }
  | { op: 'showSheet'; name?: string };

export type AxisShift = { row: boolean; at: number; to?: number; delete: boolean };

export function remapAxis(old: number, shift: AxisShift): number | null {
  if (shift.to !== undefined) {
    if (old === shift.at) return shift.to;
    if (old > shift.at && old <= shift.to) return old - 1;
    if (old < shift.at && old >= shift.to) return old + 1;
    return old;
  }
  if (shift.delete) {
    if (old === shift.at) return null;
    return old > shift.at ? old - 1 : old;
  }
  return old >= shift.at ? old + 1 : old;
}

export function reverseAxis(pos: number, shift: AxisShift): number | null {
  if (shift.to !== undefined) {
    if (pos === shift.to) return shift.at;
    if (shift.at < shift.to && pos >= shift.at && pos < shift.to) return pos + 1;
    if (shift.to < shift.at && pos > shift.to && pos <= shift.at) return pos - 1;
    return pos;
  }
  if (shift.delete) return pos >= shift.at ? pos + 1 : pos;
  if (pos === shift.at) return null;
  return pos > shift.at ? pos - 1 : pos;
}

export function remapRange(lo: number, hi: number, shift: AxisShift): [number, number] | null {
  if (shift.to !== undefined) {
    if (lo === hi) {
      const m = remapAxis(lo, shift);
      return m === null ? null : [m, m];
    }
    return null;
  }
  if (shift.delete) {
    if (shift.at < lo) return [lo - 1, hi - 1];
    if (shift.at > hi) return [lo, hi];
    if (lo === hi) return null;
    return [lo, hi - 1];
  }
  const a = remapAxis(lo, shift),
    b = remapAxis(hi, shift);
  if (a === null || b === null) return null;
  return [a, b];
}

function columnIndexOf(name: string): number {
  let n = 0;
  for (let i = 0; i < name.length; i++) n = n * 26 + (name.toUpperCase().charCodeAt(i) - 64);
  return n;
}

function remapCellPair(colLock: string, col: string, rowLock: string, row: number, shift: AxisShift): string | null {
  if (shift.row) {
    const nr = remapAxis(row, shift);
    if (nr === null) return null;
    return colLock + col + rowLock + nr;
  }
  const nc = remapAxis(columnIndexOf(col), shift);
  if (nc === null) return null;
  return colLock + columnName(nc) + rowLock + row;
}

/** Shift A1 references and ranges (e.g. SUM(A2:A4)) through ordered axis changes. */
export function shiftFormulaRef(expr: string, shifts: readonly AxisShift[], sheetName?: string): string | null {
  if (!shifts.length) return expr;
  let current = expr;
  const targetLower = sheetName?.toLowerCase();
  const tokenRe =
    /"(?:""|[^"])*"|((?:'(?:''|[^'])+'|[\w.]+)!)(\$?)([A-Za-z]{1,3})(\$?)(\d+)(?::(\$?)([A-Za-z]{1,3})(\$?)(\d+))?|(?<![A-Za-z0-9_.])(\$?)([A-Za-z]{1,3})(\$?)(\d+)(?::(\$?)([A-Za-z]{1,3})(\$?)(\d+))?(?![A-Za-z0-9_(.])/g;
  for (const shift of shifts) {
    let invalid = false;
    current = current.replace(tokenRe, (...args) => {
      const full: string = args[0];
      if (full.startsWith('"')) return full;
      const prefix: string | undefined = args[1];
      if (prefix) {
        const clean = prefix.slice(0, -1).replace(/^'|'$/g, '').replace(/''/g, "'").toLowerCase();
        if (targetLower && clean !== targetLower) return full;
      }
      const cl1: string = prefix ? args[2] : args[10];
      const c1: string = prefix ? args[3] : args[11];
      const rl1: string = prefix ? args[4] : args[12];
      const r1Str: string = prefix ? args[5] : args[13];
      const cl2: string | undefined = prefix ? args[6] : args[14];
      const c2: string | undefined = prefix ? args[7] : args[15];
      const rl2: string | undefined = prefix ? args[8] : args[16];
      const r2Str: string | undefined = prefix ? args[9] : args[17];
      const r1 = Number(r1Str);
      if (!r1) return full;
      if (c2 && r2Str) {
        const r2 = Number(r2Str);
        if (shift.row) {
          const lo = Math.min(r1, r2),
            hi = Math.max(r1, r2);
          const mapped = remapRange(lo, hi, shift);
          if (!mapped) {
            invalid = true;
            return full;
          }
          const [nlo, nhi] = mapped;
          const [nr1, nr2] = r1 <= r2 ? [nlo, nhi] : [nhi, nlo];
          return (prefix ?? '') + cl1 + c1 + rl1 + nr1 + ':' + (cl2 ?? '') + c2 + (rl2 ?? '') + nr2;
        } else {
          const ci1 = columnIndexOf(c1),
            ci2 = columnIndexOf(c2);
          const lo = Math.min(ci1, ci2),
            hi = Math.max(ci1, ci2);
          const mapped = remapRange(lo, hi, shift);
          if (!mapped) {
            invalid = true;
            return full;
          }
          const [nlo, nhi] = mapped;
          const [nc1, nc2] = ci1 <= ci2 ? [nlo, nhi] : [nhi, nlo];
          return (prefix ?? '') + cl1 + columnName(nc1) + rl1 + r1 + ':' + (cl2 ?? '') + columnName(nc2) + (rl2 ?? '') + r2;
        }
      }
      const mapped = remapCellPair(cl1, c1, rl1, r1, shift);
      if (mapped === null) {
        invalid = true;
        return full;
      }
      return (prefix ?? '') + mapped;
    });
    if (invalid) return null;
  }
  return current;
}

export type Style = {
  font?: string;
  size?: number;
  border?: boolean;
  bold?: boolean;
  italic?: boolean;
  colour?: string;
  fill?: string;
  align?: 'left' | 'center' | 'right';
  format?: 'general' | 'currency' | 'percent' | 'date' | 'number';
  decimals?: number;
  symbol?: string;
  wrap?: boolean;
  underline?: boolean;
  strike?: boolean;
  valign?: 'top' | 'center' | 'bottom';
  /** The line of one side, such as `thin #000000` or `none`. */
  borderTop?: string;
  borderRight?: string;
  borderBottom?: string;
  borderLeft?: string;
  /** Degrees to the left, or 255 for letters below each other. */
  turn?: number;
  /** Whether a yes or no is shown as a tick box. */
  tick?: boolean;
  /** Whether the cell stays closed on a protected sheet. */
  locked?: boolean;
  /** Start again from a plain cell. */
  reset?: boolean;
};
export type Edit = {
  row: number;
  column: number;
  kind?: 'text' | 'number' | 'clear' | 'formula' | 'boolean' | 'date';
  value?: string;
  style?: Style;
};
/** Formulas keep their relative places when they are pasted somewhere else. */
export function moved(formula: string, rows: number, columns: number): string {
  return formula.replace(
    /"(?:[^"]|"")*"|'(?:[^']|'')*'!|[A-Za-z_][A-Za-z_0-9.]*[!(]|\d+(?:\.\d+)?[Ee][+-]?\d+|(?<![A-Za-z0-9_.$])(\$?)([A-Za-z]{1,3})(\$?)(\d+)(?![A-Za-z0-9_.])/g,
    (token, fixed?: string, name?: string, still?: string, row?: string) => {
      if (!name) return token;
      const r = still ? Number(row) : Number(row) + rows,
        c = fixed ? columnIndexOf(name) : columnIndexOf(name) + columns;
      if (r < 1 || r > 1048576 || c < 1 || c > 16384) throw Error('A formula would point outside the sheet here.');
      return fixed + columnName(c) + still + r;
    },
  );
}
type Entry = { edit: Edit; cell: SheetCell };
type Position = { row: number; column: number };
type Delta = { key: string; before?: Entry; after: Entry };
type LayoutSnapshot = {
  steps: LayoutStep[];
  shifts: AxisShift[];
  cells: Map<string, Entry>;
  cached: Map<string, Entry>;
  extraRows: number;
  extraColumns: number;
  rowCount: number;
  colCount: number;
  hiddenRows: number[];
  hiddenColumns: number[];
  merged: [number, number, number, number][];
  widths: number[];
  frozenRows: number;
  frozenColumns: number;
  heading: number;
  sheetName: string;
  sheets: SheetView['book']['sheets'];
  selection: GridRange;
};
type Step = {
  prior: Map<string, Entry>;
  recalculated: Map<string, Entry>;
  items: Delta[];
  beforeLayout?: LayoutSnapshot;
  afterLayout?: LayoutSnapshot;
  /** Rows and columns that the sheet got because something was typed after its last ones. */
  grown?: { rows: number; columns: number };
  id: number;
  previous: number;
  cost: number;
};
type Answer = { updated?: Array<Position & { value: number }>; results: Array<Position & { value: number }> };

const key = (r: number, c: number) => r + ',' + c;
const maxCells = 10000;
const encoder = new TextEncoder();
const limit = () => Error('Choose fewer cells. A workbook copy can include up to 10,000 changed cells and 900 KB of changes.');

function display(raw: string, { format, decimals: minimumFractionDigits = 2, symbol = '$' }: Style, convention: string) {
  const n = Number(raw);
  if (!Number.isFinite(n)) return raw;
  const places = { minimumFractionDigits, maximumFractionDigits: minimumFractionDigits };
  if (format === 'number') return n.toLocaleString(undefined, places);
  if (format === 'percent') return n.toLocaleString(undefined, { style: 'percent', ...places });
  if (format === 'currency') return (n < 0 ? '-' : '') + symbol + Math.abs(n).toLocaleString(undefined, places);
  if (format === 'date') {
    if (n < 0 || n > 2958465) throw Error('Use an Excel date number between 0 and 2958465.');
    if (convention !== '1904' && Math.floor(n) === 60) return '1900-02-29';
    const epoch = convention === '1904' ? Date.UTC(1904, 0, 1) : Date.UTC(1899, 11, n < 60 ? 31 : 30);
    return new Date(epoch + Math.floor(n) * 86400000).toISOString().slice(0, 10);
  }
  return raw;
}

// Never infer a number from an identifier, a date or a value Excel would round.
export function typed(text: string, allowFormula: boolean): Pick<Edit, 'kind' | 'value'> {
  if (text.length > 32767 || /[\x00-\x08\x0b\x0c\x0e-\x1f]/.test(text)) throw Error('Enter plain text up to 32,767 characters.');
  if (!text) return { kind: 'clear', value: '' };
  if (allowFormula && text.startsWith('=')) return { kind: 'formula', value: text };
  if (allowFormula && /^(TRUE|FALSE)$/i.test(text)) return { kind: 'boolean', value: text.toUpperCase() };
  if (
    allowFormula &&
    /^\d{4}-\d{2}-\d{2}$/.test(text) &&
    Number.isFinite(Date.parse(text)) &&
    new Date(text).toISOString().slice(0, 10) === text
  )
    return { kind: 'date', value: text };
  if (allowFormula && text.startsWith("'")) return { kind: 'text', value: text.slice(1) };
  if (/^-?(?:0|[1-9]\d*)(?:\.\d+)?$/.test(text) && text.replace(/[-.]/g, '').length <= 15) return { kind: 'number', value: text };
  return { kind: 'text', value: text };
}

/** Cells as the text of a clipboard. */
export function block(lines: string[][]) {
  const quote = (s: string) => (/[\t\n\r"]/.test(s) ? '"' + s.replaceAll('"', '""') + '"' : s);
  return lines.map((line) => line.map(quote).join('\t')).join('\n');
}
// Excel's clipboard text quotes embedded tabs and line breaks.
export function pasted(text: string) {
  if (text.length > 900000) throw limit();
  const lines: string[][] = [];
  let row: string[] = [],
    field = '',
    quoted = false,
    closing = false,
    n = 0;
  const flush = () => {
    if (++n > maxCells) throw limit();
    row.push(field);
    field = '';
    closing = false;
  };
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (quoted) {
      if (ch !== '"') field += ch;
      else if (text[i + 1] === '"') {
        field += '"';
        i++;
      } else {
        quoted = false;
        closing = true;
      }
    } else if (ch === '\t') flush();
    else if (ch === '\n' || ch === '\r') {
      flush();
      lines.push(row);
      row = [];
      if (ch === '\r' && text[i + 1] === '\n') i++;
    } else if (closing) throw Error('Check the quotes in the pasted cells.');
    else if (ch === '"' && !field) quoted = true;
    else field += ch;
  }
  if (quoted) throw Error('Check the quotes in the pasted cells.');
  if (row.length || field || closing) {
    flush();
    lines.push(row);
  }
  if (!lines.length) throw Error('Copy some cells first.');
  return lines;
}
export function shifted(text: string, n: number) {
  return text.replace(
    /'(?:[^']|'')*'!|[A-Za-z_][A-Za-z_0-9.]*!|(?:\d+(?:\.\d+)?[Ee][+-]?\d+)|(\$?[A-Za-z]{1,3})(\$?)(\d+)/g,
    (token, name, absolute, row) => (!name ? token : name + absolute + (absolute ? row : Number(row) + n)),
  );
}
const days = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
export function nextValue(seed: string, index: number) {
  const day = days.indexOf(seed);
  if (day !== -1) return days[(day + index) % 7]!;
  if (/^\d{4}-\d\d-\d\d$/.test(seed)) {
    const d = new Date(seed + 'T00:00:00Z');
    if (Number.isFinite(d.getTime()) && d.toISOString().slice(0, 10) === seed) {
      d.setUTCDate(d.getUTCDate() + index);
      if (d.getUTCFullYear() < 10000) return d.toISOString().slice(0, 10);
    }
  }
  if (/^-?\d+$/.test(seed) && seed.length <= 15) {
    const value = String(Number(seed) + index);
    return seed.startsWith('0') ? value.padStart(seed.length, '0') : value;
  }
  throw Error('Start with a whole number, an ISO date such as 2026-03-01, or a weekday such as Monday.');
}

export function createEditor(view: SheetView) {
  const original = view.cell.bind(view);
  const origSheet = view.sheet;
  const origBook = view.book;
  const origHiddenRows = [...view.sheet.hiddenRows];
  const origHiddenColumns = [...view.sheet.hiddenColumns];
  const origMerged = view.sheet.merged.map((m) => [m[0], m[1], m[2], m[3]] as [number, number, number, number]);
  const origWidths = [...view.sheet.widths];
  const origFrozenRows = view.sheet.frozenRows;
  const origFrozenColumns = view.sheet.frozenColumns;
  const origHeading = view.heading;
  const origSheets = view.book.sheets.map((s) => ({ ...s }));
  const origRowCount = view.sheet.delimiter
    ? (view.sheet.rows.at(-1)?.row ?? 0)
    : Math.max(view.allRows.at(-1) ?? 0, ...origHiddenRows, view.sheet.rows.at(-1)?.row ?? 0);
  const origColCount = Math.max(view.columns.at(-1) ?? 0, ...origHiddenColumns, origWidths.length);
  const rowCount = ref(origRowCount);
  const colCount = ref(origColCount);
  const layoutSteps = shallowRef<LayoutStep[]>([]);
  const shifts = shallowRef<AxisShift[]>([]);
  const cells = shallowRef(new Map<string, Entry>());
  const cached = shallowRef(new Map<string, Entry>());
  const existing = view.sheet.rows.some((row) => row.cells.some((c) => c.formula !== null && c.text && !c.doubtful));
  const undo: Step[] = [],
    redo: Step[] = [];
  const version = ref(0),
    saved = ref(0),
    pending = ref(false);
  let next = 0,
    bytes = 0;
  function baseCell(r: number, c: number): SheetCell | undefined {
    const activeShifts = shifts.value;
    if (!activeShifts.length) return original(r, c);
    let or = r,
      oc = c;
    for (let i = activeShifts.length - 1; i >= 0; i--) {
      const sh = activeShifts[i]!;
      if (sh.row) {
        const mapped = reverseAxis(or, sh);
        if (mapped === null) return undefined;
        or = mapped;
      } else {
        const mapped = reverseAxis(oc, sh);
        if (mapped === null) return undefined;
        oc = mapped;
      }
    }
    const base = original(or, oc);
    if (!base || base.formula == null) return base;
    const shiftedFormula = shiftFormulaRef(base.formula, activeShifts, origSheet.name);
    if (shiftedFormula === null) return { ...base, doubtful: true };
    if (shiftedFormula === base.formula) return base;
    return { ...base, formula: shiftedFormula };
  }
  view.changedCells = function* () {
    yield* cells.value.values();
    yield* cached.value.values();
  };
  view.cell = (r, c) => cells.value.get(key(r, c))?.cell ?? cached.value.get(key(r, c))?.cell ?? baseCell(r, c);
  const lookup = (r: number, c: number) => cells.value.get(key(r, c))?.edit;
  const position = (r: number, c: number): Position => {
    const row = view.rows[r - 1],
      column = view.columns[c - 1];
    if (!row || !column) throw Error('These cells do not fit. Select a smaller block inside the sheet.');
    if (baseCell(row, column)?.formula != null)
      throw Error(columnName(column) + row + ' contains an imported formula. Choose another cell.');
    if (view.sheet.merged.some(([a, b, d, e]) => row >= a && row <= d && column >= b && column <= e))
      throw Error('Choose a cell outside a merged range.');
    return { row, column };
  };
  /** Rows and columns that the next change adds. */
  let growth = { rows: 0, columns: 0 };
  /** Makes empty cells after the data a part of the sheet, up to this one. */
  function reach(r: number, c: number) {
    const before = { rows: view.extraRows, columns: view.extraColumns };
    while (r > view.rows.length || c > view.columns.length) {
      const { rows, columns } = view.room;
      if ((r > view.rows.length && !rows.length) || (c > view.columns.length && !columns.length)) break;
      const row = r > view.rows.length ? (rowOf(view, r) ?? rows.at(-1)!) : 0,
        column = c > view.columns.length ? (columnOf(view, c) ?? columns.at(-1)!) : 0;
      view.extend(row, column);
    }
    growth = { rows: view.extraRows - before.rows, columns: view.extraColumns - before.columns };
  }
  /** Runs a change. The empty cells it needed go again when it fails. */
  function growing(r: number, c: number, run: () => void | Promise<void>) {
    reach(r, c);
    const added = growth;
    const back = (e: unknown): never => {
      shrink(added);
      throw e;
    };
    try {
      return run()?.catch(back);
    } catch (e) {
      return back(e);
    } finally {
      growth = { rows: 0, columns: 0 };
    }
  }
  function shrink({ rows, columns }: { rows: number; columns: number }) {
    view.extraRows = Math.max(0, view.extraRows - rows);
    view.extraColumns = Math.max(0, view.extraColumns - columns);
  }
  function captureLayout(): LayoutSnapshot {
    return {
      steps: [...layoutSteps.value],
      shifts: [...shifts.value],
      cells: new Map(cells.value),
      cached: new Map(cached.value),
      extraRows: view.extraRows,
      extraColumns: view.extraColumns,
      rowCount: rowCount.value,
      colCount: colCount.value,
      hiddenRows: [...view.sheet.hiddenRows],
      hiddenColumns: [...view.sheet.hiddenColumns],
      merged: view.sheet.merged.map((m) => [m[0], m[1], m[2], m[3]] as [number, number, number, number]),
      widths: [...view.sheet.widths],
      frozenRows: view.sheet.frozenRows,
      frozenColumns: view.sheet.frozenColumns,
      heading: view.heading,
      sheetName: view.sheet.name,
      sheets: view.book.sheets.map((s) => ({ ...s })),
      selection: { ...view.selection },
    };
  }
  function restoreLayout(snap: LayoutSnapshot) {
    layoutSteps.value = snap.steps;
    shifts.value = snap.shifts;
    cells.value = snap.cells;
    cached.value = snap.cached;
    rowCount.value = snap.rowCount;
    colCount.value = snap.colCount;
    view.extraRows = snap.extraRows;
    view.extraColumns = snap.extraColumns;
    view.heading = snap.heading;
    view.sheet = {
      ...view.sheet,
      name: snap.sheetName,
      hiddenRows: [...snap.hiddenRows],
      hiddenColumns: [...snap.hiddenColumns],
      merged: snap.merged.map((m) => [m[0], m[1], m[2], m[3]] as [number, number, number, number]),
      widths: [...snap.widths],
      frozenRows: snap.frozenRows,
      frozenColumns: snap.frozenColumns,
    };
    view.book = { ...view.book, sheets: snap.sheets.map((s) => ({ ...s })) };
    view.selection = { ...snap.selection };
  }
  function syncViewBounds(nextRowCount: number, nextColCount: number, realHiddenRows: number[], realHiddenCols: number[]) {
    const extraR = Math.max(0, nextRowCount - origRowCount);
    const extraC = Math.max(0, nextColCount - origColCount);
    const hiddenR = new Set(realHiddenRows);
    for (let r = nextRowCount + 1; r <= origRowCount; r++) hiddenR.add(r);
    const hiddenC = new Set(realHiddenCols);
    for (let c = nextColCount + 1; c <= origColCount; c++) hiddenC.add(c);
    view.extraRows = extraR;
    view.extraColumns = extraC;
    return {
      hiddenRows: [...hiddenR].sort((a, b) => a - b),
      hiddenColumns: [...hiddenC].sort((a, b) => a - b),
    };
  }
  function validSheetName(name: string, existingSheets: readonly { name: string }[]) {
    const trimmed = name.trim();
    if (
      !trimmed ||
      trimmed !== name ||
      trimmed.length > 31 ||
      /[*?:\/\\\[\]]/.test(trimmed) ||
      /[\x00-\x1f]/.test(trimmed) ||
      trimmed.startsWith("'") ||
      trimmed.endsWith("'") ||
      trimmed.toLowerCase() === 'history' ||
      existingSheets.some((s) => s.name.toLowerCase() === trimmed.toLowerCase())
    ) {
      throw Error('Choose a different sheet name of up to 31 characters.');
    }
  }
  function shiftEntryMap(map: Map<string, Entry>, shift: AxisShift, isFormulaMap: boolean) {
    const nextMap = new Map<string, Entry>();
    for (const item of map.values()) {
      const nr = shift.row ? remapAxis(item.edit.row, shift) : item.edit.row;
      const nc = !shift.row ? remapAxis(item.edit.column, shift) : item.edit.column;
      if (nr === null || nc === null) continue;
      let nextEdit: Edit = { ...item.edit, row: nr, column: nc };
      let nextCell: SheetCell = { ...item.cell, column: nc };
      if (nextEdit.kind === 'formula' && nextEdit.value) {
        const shiftedVal = shiftFormulaRef(nextEdit.value, [shift], origSheet.name);
        if (shiftedVal === null) {
          nextCell = { ...nextCell, doubtful: true };
        } else {
          nextEdit = { ...nextEdit, value: shiftedVal };
          nextCell = { ...nextCell, formula: shiftedVal.replace(/^=/, '') };
        }
      } else if (isFormulaMap && nextCell.formula != null) {
        const shiftedF = shiftFormulaRef(nextCell.formula, [shift], origSheet.name);
        if (shiftedF === null) nextCell = { ...nextCell, doubtful: true };
        else nextCell = { ...nextCell, formula: shiftedF };
      }
      nextMap.set(key(nr, nc), { edit: nextEdit, cell: nextCell });
    }
    return nextMap;
  }
  function shiftRuleSteps(list: LayoutStep[], shift: AxisShift): LayoutStep[] {
    const out: LayoutStep[] = [];
    for (const item of list) {
      if (item.op === 'colourRule' || item.op === 'choiceList') {
        const lo = shift.row ? item.firstRow : item.firstColumn;
        const hi = shift.row ? item.lastRow : item.lastColumn;
        const mapped = remapRange(lo, hi, shift);
        if (!mapped) continue;
        const [nlo, nhi] = mapped;
        out.push(shift.row ? { ...item, firstRow: nlo, lastRow: nhi } : { ...item, firstColumn: nlo, lastColumn: nhi });
      } else {
        out.push(item);
      }
    }
    return out;
  }
  function realHidden(current: number[], maxCount: number) {
    return current.filter((n) => n <= maxCount);
  }
  function applyLayout(step: LayoutStep) {
    if (pending.value) throw Error('Wait for the current calculation to finish.');
    if (view.order) throw Error('Clear filters and restore the original order before changing the layout.');
    const beforeLayout = captureLayout();
    let nextRowCount = rowCount.value;
    let nextColCount = colCount.value;
    let nextHiddenRows = realHidden(view.sheet.hiddenRows, nextRowCount);
    let nextHiddenCols = realHidden(view.sheet.hiddenColumns, nextColCount);
    let nextMerged = view.sheet.merged.map((m) => [m[0], m[1], m[2], m[3]] as [number, number, number, number]);
    let nextWidths = [...view.sheet.widths];
    let nextFrozenRows = view.sheet.frozenRows;
    let nextFrozenCols = view.sheet.frozenColumns;
    let nextHeading = view.heading;
    let nextSheetName = view.sheet.name;
    let nextSheets = view.book.sheets.map((s) => ({ ...s }));
    let nextCells = cells.value;
    let nextCached = cached.value;
    let nextShifts = [...shifts.value];
    let nextSteps = [...layoutSteps.value];
    let nextSelection = { ...view.selection };

    if (step.op === 'insertRow' || step.op === 'deleteRow' || step.op === 'moveRow') {
      const at = step.at;
      if (step.op === 'insertRow' && (at < 1 || at > nextRowCount + 1 || nextRowCount >= 1048576))
        throw Error('Choose a valid row position.');
      if (step.op === 'deleteRow' && (at < 1 || at > nextRowCount || nextRowCount <= 1))
        throw Error('Choose a valid row to delete.');
      if (step.op === 'moveRow' && (at < 1 || at > nextRowCount || step.to < 1 || step.to > nextRowCount))
        throw Error('Choose valid source and destination rows.');
      const shift: AxisShift = {
        row: true,
        at,
        delete: step.op === 'deleteRow',
        ...(step.op === 'moveRow' ? { to: step.to } : {}),
      };
      nextHiddenRows = nextHiddenRows
        .map((r) => remapAxis(r, shift))
        .filter((r): r is number => r !== null)
        .sort((a, b) => a - b);
      nextMerged = nextMerged
        .map(([a, b, c, d]) => {
          const mapped = remapRange(a, c, shift);
          if (!mapped) return null;
          const [na, nc] = mapped;
          return na === nc && b === d ? null : ([na, b, nc, d] as [number, number, number, number]);
        })
        .filter((m): m is [number, number, number, number] => m !== null);
      if (step.op === 'insertRow') {
        nextRowCount++;
        if (at <= nextFrozenRows) nextFrozenRows++;
        if (at <= nextHeading) nextHeading++;
      } else if (step.op === 'deleteRow') {
        nextRowCount--;
        if (at <= nextFrozenRows) nextFrozenRows--;
        if (at < nextHeading) nextHeading = Math.max(1, nextHeading - 1);
      }
      nextCells = shiftEntryMap(nextCells, shift, false);
      nextCached = shiftEntryMap(nextCached, shift, true);
      nextSteps = shiftRuleSteps(nextSteps, shift);
      nextShifts.push(shift);
      const maxViewRow = Math.max(1, nextRowCount - nextHiddenRows.length);
      nextSelection = {
        ...nextSelection,
        firstRow: Math.min(nextSelection.firstRow, maxViewRow),
        lastRow: Math.min(nextSelection.lastRow, maxViewRow),
      };
    } else if (step.op === 'insertColumn' || step.op === 'deleteColumn' || step.op === 'moveColumn') {
      const at = step.at;
      if (step.op === 'insertColumn' && (at < 1 || at > nextColCount + 1 || nextColCount >= 16384))
        throw Error('Choose a valid column position.');
      if (step.op === 'deleteColumn' && (at < 1 || at > nextColCount || nextColCount <= 1))
        throw Error('Choose a valid column to delete.');
      if (step.op === 'moveColumn' && (at < 1 || at > nextColCount || step.to < 1 || step.to > nextColCount))
        throw Error('Choose valid source and destination columns.');
      const shift: AxisShift = {
        row: false,
        at,
        delete: step.op === 'deleteColumn',
        ...(step.op === 'moveColumn' ? { to: step.to } : {}),
      };
      nextHiddenCols = nextHiddenCols
        .map((c) => remapAxis(c, shift))
        .filter((c): c is number => c !== null)
        .sort((a, b) => a - b);
      nextMerged = nextMerged
        .map(([a, b, c, d]) => {
          const mapped = remapRange(b, d, shift);
          if (!mapped) return null;
          const [nb, nd] = mapped;
          return a === c && nb === nd ? null : ([a, nb, c, nd] as [number, number, number, number]);
        })
        .filter((m): m is [number, number, number, number] => m !== null);
      if (step.op === 'insertColumn') {
        nextColCount++;
        if (at - 1 <= nextWidths.length) nextWidths.splice(at - 1, 0, -1);
        if (at <= nextFrozenCols) nextFrozenCols++;
      } else if (step.op === 'deleteColumn') {
        nextColCount--;
        if (at <= nextWidths.length) nextWidths.splice(at - 1, 1);
        if (at <= nextFrozenCols) nextFrozenCols--;
      } else if (at <= nextWidths.length && step.to <= nextWidths.length) {
        const [w] = nextWidths.splice(at - 1, 1);
        nextWidths.splice(step.to - 1, 0, w!);
      }
      nextCells = shiftEntryMap(nextCells, shift, false);
      nextCached = shiftEntryMap(nextCached, shift, true);
      nextSteps = shiftRuleSteps(nextSteps, shift);
      nextShifts.push(shift);
      const maxViewCol = Math.max(1, nextColCount - nextHiddenCols.length);
      nextSelection = {
        ...nextSelection,
        firstColumn: Math.min(nextSelection.firstColumn, maxViewCol),
        lastColumn: Math.min(nextSelection.lastColumn, maxViewCol),
      };
    } else if (step.op === 'hideRow') {
      if (step.at < 1 || step.at > nextRowCount) throw Error('Choose a valid row to hide.');
      if (!nextHiddenRows.includes(step.at)) nextHiddenRows = [...nextHiddenRows, step.at].sort((a, b) => a - b);
    } else if (step.op === 'unhideRow') {
      nextHiddenRows = step.at === undefined ? [] : nextHiddenRows.filter((r) => r !== step.at);
    } else if (step.op === 'hideColumn') {
      if (step.at < 1 || step.at > nextColCount) throw Error('Choose a valid column to hide.');
      if (!nextHiddenCols.includes(step.at)) nextHiddenCols = [...nextHiddenCols, step.at].sort((a, b) => a - b);
    } else if (step.op === 'unhideColumn') {
      nextHiddenCols = step.at === undefined ? [] : nextHiddenCols.filter((c) => c !== step.at);
    } else if (step.op === 'merge') {
      const { firstRow: a, firstColumn: b, lastRow: c, lastColumn: d } = step;
      if (a < 1 || b < 1 || c < a || d < b || (a === c && b === d)) throw Error('Select at least two cells to merge.');
      if (c > nextRowCount || d > nextColCount)
        throw Error('Merge cells inside the used part of the sheet, or type something further out first.');
      if (nextMerged.some(([r0, c0, r1, c1]) => r0! <= c && r1! >= a && c0! <= d && c1! >= b))
        throw Error('That selection overlaps an existing merged range.');
      nextMerged.push([a, b, c, d]);
    } else if (step.op === 'unmerge') {
      const { firstRow: a, firstColumn: b, lastRow: c, lastColumn: d } = step;
      nextMerged = nextMerged.filter(([r0, c0, r1, c1]) => !(r0! <= c && r1! >= a && c0! <= d && c1! >= b));
    } else if (step.op === 'freeze') {
      if (
        step.rows < 0 ||
        step.columns < 0 ||
        step.rows >= Math.max(1, nextRowCount) ||
        step.columns >= Math.max(1, nextColCount)
      )
        throw Error('Choose fewer frozen rows or columns than the sheet size.');
      nextFrozenRows = step.rows;
      nextFrozenCols = step.columns;
      nextSteps = nextSteps.filter((s) => s.op !== 'freeze' && s.op !== 'unfreeze');
    } else if (step.op === 'unfreeze') {
      nextFrozenRows = 0;
      nextFrozenCols = 0;
      nextSteps = nextSteps.filter((s) => s.op !== 'freeze' && s.op !== 'unfreeze');
    } else if (step.op === 'colourRule') {
      if (!/^#[0-9a-f]{6}$/i.test(step.fill)) throw Error('Choose a valid fill colour.');
      if ((step.kind === 'greater' || step.kind === 'less') && !Number.isFinite(Number(step.value)))
        throw Error('Enter a number to compare.');
      if (step.kind === 'contains' && !step.value) throw Error('Enter text to match.');
    } else if (step.op === 'choiceList') {
      const joined = step.values.join(',');
      if (!step.values.length || joined.length > 255 || step.values.some((v) => !v.trim() || /[,"\x00-\x1f]/.test(v)))
        throw Error('Use a list of up to 255 characters without commas or quotes.');
    } else if (step.op === 'addSheet') {
      validSheetName(step.name, nextSheets);
      nextSheets.push({ name: step.name, hidden: false, rows: 0, columns: 0 });
    } else if (step.op === 'copySheet') {
      validSheetName(step.name, nextSheets);
      nextSheets.push({ name: step.name, hidden: false, rows: nextRowCount, columns: nextColCount });
    } else if (step.op === 'renameSheet') {
      validSheetName(
        step.name,
        nextSheets.filter((s) => s.name !== nextSheetName),
      );
      const idx = nextSheets.findIndex((s) => s.name === nextSheetName);
      if (idx !== -1) nextSheets[idx] = { ...nextSheets[idx]!, name: step.name };
      nextSheetName = step.name;
    } else if (step.op === 'deleteSheet') {
      if (nextSheets.filter((s) => !s.hidden).length < 2) throw Error('A workbook needs at least one visible sheet.');
      nextSheets = nextSheets.filter((s) => s.name !== nextSheetName);
    } else if (step.op === 'moveSheet') {
      if (step.at < 1 || step.at > nextSheets.length) throw Error('Choose a valid sheet position.');
      const idx = nextSheets.findIndex((s) => s.name === nextSheetName);
      if (idx !== -1) {
        const [item] = nextSheets.splice(idx, 1);
        nextSheets.splice(step.at - 1, 0, item!);
      }
    } else if (step.op === 'hideSheet') {
      if (nextSheets.filter((s) => !s.hidden).length < 2) throw Error('Keep at least one visible sheet.');
      const target = step.name ?? nextSheetName;
      nextSheets = nextSheets.map((s) => (s.name === target ? { ...s, hidden: true } : s));
    } else if (step.op === 'showSheet') {
      const target = step.name ?? nextSheetName;
      nextSheets = nextSheets.map((s) => (s.name === target ? { ...s, hidden: false } : s));
    }

    nextSteps.push(step);
    const { hiddenRows, hiddenColumns } = syncViewBounds(nextRowCount, nextColCount, nextHiddenRows, nextHiddenCols);
    const afterLayout: LayoutSnapshot = {
      steps: nextSteps,
      shifts: nextShifts,
      cells: nextCells,
      cached: nextCached,
      extraRows: view.extraRows,
      extraColumns: view.extraColumns,
      rowCount: nextRowCount,
      colCount: nextColCount,
      hiddenRows,
      hiddenColumns,
      merged: nextMerged,
      widths: nextWidths,
      frozenRows: nextFrozenRows,
      frozenColumns: nextFrozenCols,
      heading: nextHeading,
      sheetName: nextSheetName,
      sheets: nextSheets,
      selection: nextSelection,
    };
    const cost = JSON.stringify(step).length + 256;
    bytes += cost;
    undo.push({
      prior: cached.value,
      recalculated: nextCached,
      items: [],
      beforeLayout,
      afterLayout,
      previous: version.value,
      id: ++next,
      cost,
    });
    while (undo.length > 200 || (bytes > 16_000_000 && undo.length > 1)) bytes -= undo.shift()!.cost;
    redo.length = 0;
    restoreLayout(afterLayout);
    version.value = next;
  }
  function dropdownAt(row: number, column: number): string[] | undefined {
    for (let i = layoutSteps.value.length - 1; i >= 0; i--) {
      const s = layoutSteps.value[i]!;
      if (s.op === 'choiceList' && row >= s.firstRow && row <= s.lastRow && column >= s.firstColumn && column <= s.lastColumn)
        return s.values;
    }
    return undefined;
  }
  function colourStyle(row: number, column: number): { fill: string; colour: string } | undefined {
    for (let i = layoutSteps.value.length - 1; i >= 0; i--) {
      const s = layoutSteps.value[i]!;
      if (s.op === 'colourRule' && row >= s.firstRow && row <= s.lastRow && column >= s.firstColumn && column <= s.lastColumn) {
        const c = view.cell(row, column);
        const text = c?.text ?? '';
        const n = Number(text);
        const match =
          s.kind === 'contains'
            ? text.toLowerCase().includes(s.value.toLowerCase())
            : !!text.trim() && Number.isFinite(n) && (s.kind === 'less' ? n < Number(s.value) : n > Number(s.value));
        if (match) return { fill: s.fill, colour: contrast(s.fill) };
      }
    }
    return undefined;
  }
  function params(edits: Edit[]) {
    const s = view.sheet;
    return {
      sheet: origSheet.name,
      edits,
      ...(layoutSteps.value.length ? { steps: layoutSteps.value, editsAfterLayout: true } : {}),
      ...(s.delimiter
        ? {
            options: {
              ...defaultImportOptions(),
              delimiter: s.delimiter,
              encoding: s.encoding.toLowerCase(),
              dateConvention: s.dateConvention,
              headerRow: Math.max(0, origSheet.heading - 1),
            },
          }
        : {}),
    };
  }
  function entry(edit: Edit, result?: number): Entry {
    const { row, column, value, kind, style } = edit;
    const source = baseCell(row, column);
    const raw = kind === 'formula' ? String(result) : (value ?? source?.raw ?? '');
    const numeric = kind === 'formula' || kind === 'number' || (!kind && source?.kind === 'number');
    const text =
      !kind && !style?.format ? (source?.text ?? '') : numeric ? display(raw, style ?? {}, view.sheet.dateConvention) : raw;
    return {
      edit,
      cell: {
        column,
        look: source?.look ?? 0,
        kind: numeric ? 'number' : kind === 'date' ? 'date' : kind ? 'text' : (source?.kind ?? 'text'),
        formula: kind === 'formula' ? value!.slice(1) : null,
        raw,
        text,
        doubtful: false,
      },
    };
  }
  function change(changes: Edit[], restore = false) {
    if (pending.value) throw Error('Wait for the current calculation to finish.');
    const current = cells.value,
      grown = growth;
    const edits = new Map([...current].map(([k, item]) => [k, item.edit]));
    for (const patch of changes) {
      if (patch.kind && patch.kind !== 'clear') {
        const list = dropdownAt(patch.row, patch.column);
        if (list && !list.includes(patch.value ?? '')) {
          throw Error('Choose a value from the list for this cell.');
        }
      }
      const k = key(patch.row, patch.column);
      const old = edits.get(k);
      edits.set(k, {
        ...old,
        ...patch,
        ...(patch.style ? { style: patch.style.reset ? patch.style : { ...old?.style, ...patch.style } } : {}),
      });
    }
    if (edits.size > maxCells) throw limit();
    const request = params([...edits.values()]);
    let remaining = 880000;
    for (const edit of request.edits) {
      remaining -= encoder.encode(JSON.stringify(edit)).length + 1;
      if (remaining < 0) throw limit();
    }
    const commit = (answer: Answer) => {
      const values = new Map(answer.results.map((x) => [key(x.row, x.column), x.value]));
      const items: Delta[] = [];
      const updated = new Map(current);
      for (const [k, edit] of edits) {
        const before = current.get(k);
        if (before?.edit === edit && edit.kind !== 'formula') continue;
        const result = values.get(k);
        if (edit.kind === 'formula' && !Number.isFinite(result))
          throw Error('The formula could not be calculated. Check the cell addresses.');
        if (before?.edit === edit && before.cell.raw === String(result)) continue;
        const after = entry(edit, result);
        items.push({ key: k, before, after });
        updated.set(k, after);
      }
      const recalculated = new Map<string, Entry>();
      for (const { row, column, value } of answer.updated ?? []) {
        const source = original(row, column);
        if (source?.formula == null || !Number.isFinite(value)) continue;
        recalculated.set(key(row, column), {
          edit: { row, column },
          cell: { ...source, raw: String(value), text: String(value), doubtful: false },
        });
      }
      const cost = JSON.stringify(items).length + recalculated.size * 128;
      bytes += cost;
      undo.push({ prior: cached.value, recalculated, items, grown, previous: version.value, id: ++next, cost });
      while (undo.length > 200 || (bytes > 16_000_000 && undo.length > 1)) bytes -= undo.shift()!.cost;
      redo.length = 0;
      cached.value = recalculated;
      cells.value = updated;
      version.value = next;
    };
    if (!existing && !restore && !request.edits.some((x) => x.kind === 'formula')) return commit({ results: [] });
    pending.value = true;
    return call('runTool', { kind: 'sheet.check', handles: [view.file!.handle], params: request })
      .then((answer) => commit(answer as Answer))
      .finally(() => {
        pending.value = false;
      });
  }
  function replay(back: boolean) {
    if (pending.value) return;
    const step = (back ? undo : redo).pop();
    if (!step) return;
    if (step.beforeLayout && step.afterLayout) {
      restoreLayout(back ? step.beforeLayout : step.afterLayout);
      (back ? redo : undo).push(step);
      bytes += back ? -step.cost : step.cost;
      version.value = back ? step.previous : step.id;
      return;
    }
    const updated = new Map(cells.value);
    for (const item of step.items) {
      const value = back ? item.before : item.after;
      if (value) updated.set(item.key, value);
      else updated.delete(item.key);
    }
    (back ? redo : undo).push(step);
    bytes += back ? -step.cost : step.cost;
    cached.value = back ? step.prior : step.recalculated;
    version.value = back ? step.previous : step.id;
    cells.value = updated;
    const { rows = 0, columns = 0 } = step.grown ?? {};
    if (rows || columns) shrink(back ? { rows, columns } : { rows: -rows, columns: -columns });
  }
  function block(area: GridRange, fn: (row: number, column: number) => Partial<Edit>) {
    if ((area.lastRow - area.firstRow + 1) * (area.lastColumn - area.firstColumn + 1) > maxCells) throw limit();
    return growing(area.lastRow, area.lastColumn, () => {
      const changes: Edit[] = [];
      for (let r = area.firstRow; r <= area.lastRow; r++) {
        for (let c = area.firstColumn; c <= area.lastColumn; c++) {
          const edit = fn(r, c);
          if (!edit.style || edit.kind || Object.keys(edit.style).length) changes.push({ ...position(r, c), ...edit });
        }
      }
      return change(changes);
    });
  }
  const changes = () => [...cells.value.values()].map((item) => item.edit);
  return {
    changes,
    lookup,
    layout: applyLayout,
    colourStyle,
    dropdownAt,
    get layoutSteps() {
      return layoutSteps.value;
    },
    params: () => params(changes()),
    position,
    get count() {
      return cells.value.size + layoutSteps.value.length;
    },
    get pending() {
      return pending.value;
    },
    get dirty() {
      return (cells.value.size > 0 || layoutSteps.value.length > 0) && version.value !== saved.value;
    },
    get canUndo() {
      return version.value !== 0 && undo.length > 0;
    },
    get canRedo() {
      return version.value !== next && redo.length > 0;
    },
    markSaved() {
      saved.value = version.value;
    },
    restore(list: Edit[]) {
      if (!Array.isArray(list) || list.length > maxCells) throw limit();
      let rows = 0,
        columns = 0;
      for (const { row, column } of list) {
        if (
          !Number.isSafeInteger(row) ||
          !Number.isSafeInteger(column) ||
          row < 1 ||
          column < 1 ||
          row > 1048576 ||
          column > 16384 ||
          original(row, column)?.formula != null
        )
          throw limit();
        if (
          view.sheet.hiddenRows.includes(row) ||
          view.sheet.hiddenColumns.includes(column) ||
          view.sheet.merged.some(([a, b, c, d]) => row >= a && row <= c && column >= b && column <= d)
        )
          throw Error('The saved range is no longer available.');
        rows = Math.max(rows, row);
        columns = Math.max(columns, column);
      }
      view.extend(rows, columns);
      return change(list, true);
    },
    discard() {
      if (!pending.value) {
        view.extraRows = view.extraColumns = 0;
        rowCount.value = origRowCount;
        colCount.value = origColCount;
        layoutSteps.value = [];
        shifts.value = [];
        view.heading = origHeading;
        view.sheet = {
          ...origSheet,
          hiddenRows: [...origHiddenRows],
          hiddenColumns: [...origHiddenColumns],
          merged: origMerged.map((m) => [m[0], m[1], m[2], m[3]] as [number, number, number, number]),
          widths: [...origWidths],
          frozenRows: origFrozenRows,
          frozenColumns: origFrozenColumns,
        };
        view.book = { ...origBook, sheets: origSheets.map((s) => ({ ...s })) };
        cached.value = new Map();
        cells.value = new Map();
        undo.length = redo.length = 0;
        version.value = saved.value = bytes = next = 0;
      }
    },
    undo: () => replay(true),
    redo: () => replay(false),
    set: (r: number, c: number, text: string, allowFormula = true) =>
      growing(r, c, () => change([{ ...position(r, c), ...typed(text, allowFormula) }])),
    appearance() {
      const { firstRow, firstColumn } = view.selection;
      return appearance(view, lookup(rowOf(view, firstRow)!, columnOf(view, firstColumn)!)?.style);
    },
    highlight(rule: Highlight) {
      const matches = highlights(view, rule);
      if (!matches.length) throw Error('No cells match. Choose another condition or selection.');
      const updates = matches.map(({ r, c, style }) => ({ ...position(r, c), style }));
      return Promise.resolve(change(updates)).then(() => updates.length);
    },
    clear() {
      // The empty cells after the data have nothing to clear.
      const { firstRow, firstColumn, lastRow, lastColumn } = view.selection;
      if (firstRow > view.rows.length || firstColumn > view.columns.length) return;
      const area = { firstRow, firstColumn, lastRow: Math.min(lastRow, view.rows.length) };
      return block({ ...area, lastColumn: Math.min(lastColumn, view.columns.length) }, () => typed('', false));
    },
    style: (style: StyleOf, range = view.selection) =>
      block(range, (r, c) => ({ style: typeof style === 'function' ? style(r, c, range) : style })),
    paste(text: string, r: number, c: number) {
      const matrix = pasted(text);
      const wide = Math.max(...matrix.map((line) => line.length));
      return growing(r + matrix.length - 1, c + wide - 1, () =>
        change(matrix.flatMap((line, i) => line.map((value, j) => ({ ...position(r + i, c + j), ...typed(value, false) })))),
      );
    },
    fill(series = false, area = view.selection) {
      if (area.firstRow === area.lastRow) throw Error('Select the starting cell and at least one row below it.');
      return block({ ...area, firstRow: area.firstRow + 1 }, (r, c) => {
        const start = position(area.firstRow, c);
        const here = view.rows[r - 1]!;
        const seed = view.cell(start.row, start.column);
        const style = lookup(start.row, start.column)?.style;
        const source = seed?.raw ?? '';
        const data = series
          ? typed(nextValue(source, r - area.firstRow), false)
          : seed?.formula
            ? typed('=' + shifted(seed.formula, here - start.row), true)
            : seed?.kind === 'text' && source
              ? { kind: 'text' as const, value: source }
              : typed(source, false);
        return style ? { ...data, style } : data;
      });
    },
  };
}
export type Editor = ReturnType<typeof createEditor>;
