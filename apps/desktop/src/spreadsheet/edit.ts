import { shallowRef, ref } from 'vue';
import type { SheetCell } from '@/bindings/SheetCell';
import type { GridRange } from '@/components/grid/grid';
import { columnName } from '@/components/grid/grid';
import { call } from '@/lib/bridge';
import { defaultImportOptions } from '@/lib/data';
import { appearance, highlights, type Highlight } from './highlight';
import type { SheetView } from './view';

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
  wrap?: boolean;
};
export type Edit = {
  row: number;
  column: number;
  kind?: 'text' | 'number' | 'clear' | 'formula' | 'boolean' | 'date';
  value?: string;
  style?: Style;
};
type Entry = { edit: Edit; cell: SheetCell };
type Position = { row: number; column: number };
type Delta = { key: string; before?: Entry; after: Entry };
type Step = {
  prior: Map<string, Entry>;
  recalculated: Map<string, Entry>;
  items: Delta[];
  id: number;
  previous: number;
  cost: number;
};
type Answer = { updated?: Array<Position & { value: number }>; results: Array<Position & { value: number }> };

const key = (r: number, c: number) => r + ',' + c;
const maxCells = 10000;
const encoder = new TextEncoder();
const limit = () => Error('Choose fewer cells. A workbook copy can include up to 10,000 changed cells and 900 KB of changes.');
const currency = new Intl.NumberFormat(undefined, { style: 'currency', currency: 'USD' });
const percent = new Intl.NumberFormat(undefined, { style: 'percent', minimumFractionDigits: 2, maximumFractionDigits: 2 });
const decimal = new Intl.NumberFormat(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 });

function display(raw: string, format: Style['format'], convention: string) {
  const n = Number(raw);
  if (!Number.isFinite(n)) return raw;
  if (format === 'number') return decimal.format(n);
  if (format === 'percent') return percent.format(n);
  if (format === 'currency') return currency.format(n);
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
  view.changedCells = function* () {
    yield* cells.value.values();
    yield* cached.value.values();
  };
  view.cell = (r, c) => cells.value.get(key(r, c))?.cell ?? cached.value.get(key(r, c))?.cell ?? original(r, c);
  const lookup = (r: number, c: number) => cells.value.get(key(r, c))?.edit;
  const position = (r: number, c: number): Position => {
    const row = view.rows[r - 1],
      column = view.columns[c - 1];
    if (!row || !column) throw Error('These cells do not fit. Select a smaller block inside the sheet.');
    if (original(row, column)?.formula != null)
      throw Error(columnName(column) + row + ' contains an imported formula. Choose another cell.');
    if (view.sheet.merged.some(([a, b, d, e]) => row >= a && row <= d && column >= b && column <= e))
      throw Error('Choose a cell outside a merged range.');
    return { row, column };
  };
  function params(edits: Edit[]) {
    const s = view.sheet;
    return {
      sheet: s.name,
      edits,
      ...(s.delimiter
        ? {
            options: {
              ...defaultImportOptions(),
              delimiter: s.delimiter,
              encoding: s.encoding.toLowerCase(),
              dateConvention: s.dateConvention,
              headerRow: 0,
            },
          }
        : {}),
    };
  }
  function entry(edit: Edit, result?: number): Entry {
    const { row, column, value, kind, style } = edit;
    const source = original(row, column);
    const raw = kind === 'formula' ? String(result) : (value ?? source?.raw ?? '');
    const numeric = kind === 'formula' || kind === 'number' || (!kind && source?.kind === 'number');
    const text =
      !kind && !style?.format ? (source?.text ?? '') : numeric ? display(raw, style?.format, view.sheet.dateConvention) : raw;
    return {
      edit,
      cell: {
        column,
        look: source?.look ?? 0,
        kind: numeric ? 'number' : kind ? 'text' : (source?.kind ?? 'text'),
        formula: kind === 'formula' ? value!.slice(1) : null,
        raw,
        text,
        doubtful: false,
      },
    };
  }
  function change(changes: Edit[], restore = false) {
    if (pending.value) throw Error('Wait for the current calculation to finish.');
    const current = cells.value;
    const edits = new Map([...current].map(([k, item]) => [k, item.edit]));
    for (const patch of changes) {
      const k = key(patch.row, patch.column);
      const old = edits.get(k);
      edits.set(k, { ...old, ...patch, ...(patch.style ? { style: { ...old?.style, ...patch.style } } : {}) });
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
      undo.push({ prior: cached.value, recalculated, items, previous: version.value, id: ++next, cost });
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
  }
  function block(area: GridRange, fn: (row: number, column: number) => Partial<Edit>) {
    const changes: Edit[] = [];
    for (let r = area.firstRow; r <= area.lastRow; r++) {
      for (let c = area.firstColumn; c <= area.lastColumn; c++) {
        if (changes.length >= maxCells) throw limit();
        changes.push({ ...position(r, c), ...fn(r, c) });
      }
    }
    return change(changes);
  }
  const changes = () => [...cells.value.values()].map((item) => item.edit);
  return {
    changes,
    lookup,
    params: () => params(changes()),
    position,
    get count() {
      return cells.value.size;
    },
    get pending() {
      return pending.value;
    },
    get dirty() {
      return cells.value.size > 0 && version.value !== saved.value;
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
        cached.value = new Map();
        cells.value = new Map();
        undo.length = redo.length = 0;
        version.value = saved.value = bytes = next = 0;
      }
    },
    undo: () => replay(true),
    redo: () => replay(false),
    set: (r: number, c: number, text: string, allowFormula = true) =>
      change([{ ...position(r, c), ...typed(text, allowFormula) }]),
    appearance() {
      const { firstRow, firstColumn } = view.selection;
      return appearance(view, lookup(view.rows[firstRow - 1]!, view.columns[firstColumn - 1]!)?.style);
    },
    highlight(rule: Highlight) {
      const matches = highlights(view, rule);
      if (!matches.length) throw Error('No cells match. Choose another condition or selection.');
      const updates = matches.map(({ r, c, style }) => ({ ...position(r, c), style }));
      return Promise.resolve(change(updates)).then(() => updates.length);
    },
    clear: () => block(view.selection, () => typed('', false)),
    style: (style: Style, range = view.selection) => block(range, () => ({ style })),
    paste(text: string, r: number, c: number) {
      const matrix = pasted(text);
      return change(matrix.flatMap((line, i) => line.map((value, j) => ({ ...position(r + i, c + j), ...typed(value, false) }))));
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
