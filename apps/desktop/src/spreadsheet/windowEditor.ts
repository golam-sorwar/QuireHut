import type { StyleOf } from './borders';
import { computed, ref, shallowRef, nextTick, onBeforeUnmount, watch, type Ref } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { SheetCell } from '@/bindings/SheetCell';
import type { WorkbookSummary } from '@/bindings/WorkbookSummary';
import type { GridRange } from '@/components/grid/grid';
import type WorkGrid from '@/components/grid/WorkGrid.vue';
import { call } from '@/lib/bridge';
import { unsaved, savers, settings } from '@/lib/store';
import { modals, useShortcuts, useVisible } from '@/lib/shortcuts';
import { reason } from './read';
import type { Aside } from './aside';
import { lastCell, type After } from './room';
import { isUsual, plainBlock, readTyped, showCell, type Numbers } from './numbers';
import { typed, pasted, nextValue, shifted, type Edit, type Style } from './edit';

export interface State {
  revision: number;
  changes: number;
  canUndo: boolean;
  canRedo: boolean;
  dirty: boolean;
  steps?: {
    op: string;
    at?: number;
    to?: number;
    name?: string;
    rows?: number;
    columns?: number;
    firstRow?: number;
    lastRow?: number;
    firstColumn?: number;
    lastColumn?: number;
    kind?: string;
    fill?: string;
    value?: string;
    values?: string[];
  }[];
  changedSheets: string[];
  /** How many sheets were added or copied since the file was opened. */
  stages?: number;
  /** The sheet to show next, because the workbook got or lost one. */
  reopen?: string;
  rows: number;
  usedRows?: number;
  columns?: number;
  sourceColumns?: number[];
  /** Where cells after the data can be typed in. */
  after?: After | null;
  widths?: number[];
  headings?: string[];
  frozen?: number;
  frozenRows?: number;
  name?: string;
  book?: WorkbookSummary;
  merged?: [number, number, number, number][];
  aside?: Aside | null;
  /** Too large for changes that touch more than cells, rows and simple rules. */
  large?: boolean;
  heading: number;
  /** How many formulas show an earlier result, in a workbook that is calculated by hand. */
  waiting?: number;
}
type Draft = { edits: Edit[]; steps?: unknown[] };
type Field = {
  cell: SheetCell;
  style?: Style;
  source: number;
  open?: boolean;
  /** What editing starts with when that is not the stored value. */
  typed?: string | null;
};
type Request = <T>(name: string, params?: Record<string, unknown>, grant?: string, others?: string[]) => Promise<T | undefined>;
interface Options {
  id?: string;
  file: OpenedFile;
  sheet: () => string;
  range: Ref<GridRange>;
  grid: Ref<InstanceType<typeof WorkGrid> | undefined>;
  detail: Ref<Field | undefined>;
  ask: Request;
  busy: Ref<string>;
  error: Ref<string>;
  message: Ref<string>;
  allowed: () => boolean;
  /** Whether the rows are filtered or sorted, so that none can follow the last one. */
  filtered: () => boolean;
  /** How numbers and dates are typed and shown in this file. */
  numbers: () => Numbers;
  refresh: (state: State) => Promise<void>;
  /** The sheets are other ones now. Shows this one. */
  reopen: (sheet: string) => Promise<void>;
  replaced: (file: OpenedFile) => void;
  /** A copy was saved beside the file, and can be read back. */
  copied?: (file: OpenedFile) => void;
}
/** The recovery copy of the whole workbook. No sheet can have this name. */
const BOOK = '*';
const sensitive = /password|passphrase|secret|token|authorization|cookie|api[ _-]?key|private[ _-]?key|bearer\s/i;
export function windowEditor(o: Options) {
  const state = shallowRef<State>();
  const line = ref<HTMLTextAreaElement>();
  const visible = useVisible();
  const draft = ref<{ row: number; column: number; initial?: string; text: string }>();
  const changing = ref(false),
    replace = ref(false),
    recovered = shallowRef<Draft>(),
    recoveryError = ref('');
  const copyLook = shallowRef<Style>();
  const editable = computed(() => o.allowed() && !recovered.value);
  const locked = computed(() => changing.value || !!o.busy.value);
  const dirty = () => !!state.value?.dirty || changing.value || (!!draft.value && draft.value.initial !== draft.value.text);
  const label = computed(() => (dirty() ? 'Not saved' : 'Saved'));
  const progress = ref(0);
  let stopFill = false;
  let alive = true,
    ticket = 0;
  let recovery: ReturnType<typeof setTimeout> | undefined;
  let writes = Promise.resolve();
  const checked = new Set<string>();
  const privateSheets = new Set<string>();
  const attempted = new Set<string>();
  function fail(e: unknown) {
    o.error.value = reason(e);
  }
  const send = (sheet: string, act: 'save' | 'clear' | 'read', data?: Draft) =>
    call('runTool', { kind: 'sheet.draft', handles: [o.file.handle], params: { act, sheet, ...data } });
  function keep(sheet: string, data?: Draft) {
    if (!data && !attempted.has(sheet)) return;
    if (data) attempted.add(sheet);
    else attempted.delete(sheet);
    writes = writes.then(async () => {
      try {
        if ((await send(sheet, data ? 'save' : 'clear', data)) === false) throw Error();
      } catch {
        recoveryError.value = 'Recovery is unavailable. Save a copy regularly.';
      }
    });
  }
  async function checkpoint() {
    clearTimeout(recovery);
    recovery = undefined;
    if (recovered.value) return;
    // Every sheet that differs from the file counts, also when a copy was saved since.
    const changed = state.value?.changedSheets ?? [],
      // What moved on one sheet counts for the formulas of another, so their changes are kept together.
      whole = !!state.value?.stages || changed.some((n) => n !== o.sheet()),
      revision = state.value?.revision,
      hidden = state.value?.stages ? privateSheets.size > 0 : changed.some((n) => privateSheets.has(n));
    if (!settings.keepUnsaved || hidden || !state.value?.dirty) {
      keep(o.sheet());
      keep(BOOK);
      return;
    }
    // An edit on its way would make the worker refuse this copy as out of date. It is taken after the edit instead.
    const later = () => {
      if (alive) recovery ||= setTimeout(() => void checkpoint(), 400);
    };
    if (changing.value) return later();
    try {
      const data = await o.ask<Draft>('draft', { whole });
      if (!alive) return;
      if (!data && (changing.value || revision !== state.value?.revision)) return later();
      if (!data || revision !== state.value?.revision) return;
      const book = (data.steps?.[0] as { op?: string } | undefined)?.op === 'book',
        name = book ? BOOK : o.sheet();
      if (data.edits.some((e) => sensitive.test(e.value ?? '')) || (book && sensitive.test(JSON.stringify(data.steps)))) {
        recoveryError.value = 'Recovery is off for private fields. Save a copy regularly.';
        keep(name);
      } else {
        keep(name, data);
        // The copy of the workbook has the changes of every sheet. It goes once a newer one of a single sheet is there.
        for (const n of [...attempted]) if (book ? n !== BOOK : n === BOOK) keep(n);
      }
    } catch {
      if (changing.value || revision !== state.value?.revision) return later();
      recoveryError.value = 'Recovery is unavailable. Save a copy regularly.';
    }
  }
  async function load(next: State | undefined, privateColumns: boolean) {
    state.value = next;
    const name = o.sheet();
    if (privateColumns) privateSheets.add(name);
    if (!settings.keepUnsaved || checked.has(name) || !o.allowed()) return;
    const first = !checked.size;
    checked.add(name);
    if (privateColumns) {
      recoveryError.value = 'Recovery is off for private fields. Save a copy regularly.';
      return;
    }
    try {
      if (next?.stages) return;
      for (const key of first ? [BOOK, name] : [name]) {
        const found = (await send(key, 'read')) as Draft | null;
        if (!alive || name !== o.sheet() || !(found?.edits?.length || found?.steps?.length)) continue;
        recovered.value = found;
        attempted.add(key);
        return;
      }
    } catch {
      recoveryError.value = 'Could not check for a recovery copy.';
    }
  }
  let losing = false;
  /** The program that held the changes ended, such as when memory ran out. The file is read again to offer the copy. */
  async function lost() {
    if (losing || !state.value) return;
    losing = true;
    while (changing.value && alive) await new Promise((resolve) => setTimeout(resolve, 20));
    clearTimeout(recovery);
    recovery = undefined;
    await writes;
    if (!alive) return;
    const here = o.sheet(),
      at = attempted.has(here) || attempted.has(BOOK) ? here : ([...attempted][0] ?? here);
    // What is being typed can still go into the same cell.
    if (at !== here) draft.value = undefined;
    state.value = undefined;
    checked.clear();
    await o.reopen(at);
    losing = false;
    if (alive && !recovered.value) o.error.value = 'This file had to be read again. Changes without a recovery copy are lost.';
  }
  function clearRecovery() {
    clearTimeout(recovery);
    recovery = undefined;
    recovered.value = undefined;
    keep(o.sheet());
    keep(BOOK);
  }
  watch(
    () => settings.keepUnsaved,
    (enabled) => {
      if (!enabled) {
        clearRecovery();
        for (const n of attempted) keep(n);
      }
    },
  );
  /** `others` are more files that the change needs, such as a picture. */
  async function update(name: string, params: Record<string, unknown>, others?: string[]) {
    let next = await o.ask<State & { progress?: number }>(name, params, undefined, others);
    try {
      while (next?.progress && alive) {
        progress.value = next.progress;
        await new Promise((resolve) => setTimeout(resolve, 0));
        if (stopFill) {
          await o.ask('change', { operation: 'cancelFill' });
          o.message.value = 'Fill cancelled. The original cells are unchanged.';
          return;
        }
        next = await o.ask<State & { progress?: number }>('change', { operation: 'continueFill' });
      }
    } finally {
      progress.value = 0;
      stopFill = false;
    }
    if (!next || !alive) return;
    if (next.reopen !== undefined) {
      recovered.value = undefined;
      if (state.value) state.value = { ...state.value, revision: next.revision, steps: [] };
      await o.reopen(next.reopen);
      return;
    }
    state.value = next;
    if (settings.keepUnsaved && !recovery && !recoveryError.value) recovery = setTimeout(() => void checkpoint(), 1600);
    await o.refresh(next);
    return next;
  }
  async function run(operation: () => Promise<unknown>, restoring = false, stay = false) {
    if (locked.value || (!editable.value && !restoring)) return false;
    changing.value = true;
    o.error.value = o.message.value = '';
    try {
      await operation();
      return alive;
    } catch (e) {
      if (alive) fail(e);
      return false;
    } finally {
      changing.value = false;
      // Changing the notice or progress row resizes the viewport. Keep the
      // active end of a selection in reach, even at the last indexed row.
      await nextTick();
      if (alive && !stay) o.grid.value?.reveal();
    }
  }
  const change = (edits: Edit[]) => update('change', { view: true, edits });
  async function restore() {
    if (!recovered.value) return;
    if (await run(() => update('history', { act: 'restore', ...recovered.value }), true)) recovered.value = undefined;
  }
  function focusLine() {
    void nextTick(() => {
      if (!draft.value || !visible.value || modals.open) return;
      line.value?.focus();
      line.value?.setSelectionRange(draft.value.text.length, draft.value.text.length);
    });
  }
  async function begin(text?: string, goingOn = text !== undefined) {
    if (!editable.value || locked.value || draft.value) return;
    o.error.value = o.message.value = '';
    const stopped = goingOn && end.refuses(o.range.value.firstRow, o.range.value.firstColumn);
    if (stopped) return void (o.error.value = stopped);
    const refuse = () => void (o.error.value = 'This cell is protected. Turn off protection in the Data menu to change it.');
    if (o.detail.value?.open === false) return refuse();
    const { firstRow: row, firstColumn: column } = o.range.value;
    if (text !== undefined) {
      const begun = (draft.value = { row, column, text });
      focusLine();
      // Typing can begin before the cell was read. A protected one closes again.
      if (state.value?.aside?.protected && !o.detail.value) {
        const data = await o.ask<Field>('cell', { row, column }).catch(() => undefined);
        if (alive && data?.open === false && draft.value?.row === begun.row && draft.value.column === begun.column) {
          cancel();
          refuse();
        }
      }
      return;
    }
    const id = ++ticket;
    try {
      const read = async () => o.detail.value ?? (await o.ask<Field>('cell', { row, column }));
      let data = await read();
      // The view changed while the cell was read, such as right after opening. The key still counts.
      if (!data && id === ticket && alive) data = await read();
      if (
        id !== ticket ||
        !data?.cell ||
        !alive ||
        draft.value ||
        row !== o.range.value.firstRow ||
        column !== o.range.value.firstColumn
      )
        return;
      if (data.open === false) return refuse();
      const c = data.cell,
        raw = showCell(data.typed ?? c.raw ?? c.text, c.kind, o.numbers());
      const initial = c.formula ? '=' + c.formula.replace(/^=/, '') : c.kind === 'text' && /^[=']/.test(raw) ? "'" + raw : raw;
      draft.value = { row, column, initial, text: initial };
      focusLine();
    } catch (e) {
      fail(e);
    }
  }
  function cancel() {
    ticket++;
    draft.value = undefined;
    o.error.value = '';
    void nextTick(() => o.grid.value?.focus());
  }
  const end = lastCell();
  watch(o.range, end.left);
  /** The cell that is being written. It ends after its text is put away, a moment later than the change itself. */
  let writing: Promise<boolean> | undefined;
  async function commit(move?: 'Tab' | 'Enter', back = false) {
    while (writing) await writing.catch(() => {});
    writing = finish(move, back);
    try {
      return await writing;
    } finally {
      writing = undefined;
    }
  }
  async function finish(move?: 'Tab' | 'Enter', back = false) {
    const d = draft.value;
    if (!d) return true;
    if (locked.value) return false;
    if (
      d.text !== d.initial &&
      !(await run(() => change([{ row: d.row, column: d.column, ...readTyped(d.text, true, o.numbers()) }])))
    ) {
      focusLine();
      return false;
    }
    draft.value = undefined;
    await nextTick();
    const n = back ? -1 : 1;
    if (move) {
      o.grid.value?.select(d.row + (move === 'Enter' ? n : 0), d.column + (move === 'Tab' ? n : 0));
      const stopped = end.stay(d, o.range.value, move, back, o.filtered());
      if (stopped) o.message.value = stopped;
    }
    o.grid.value?.focus();
    return true;
  }
  function lineKey(e: KeyboardEvent) {
    if (e.isComposing) return;
    if (e.key === 'Escape') cancel();
    else if (e.key === 'Tab' || (e.key === 'Enter' && !e.altKey)) void commit(e.key, e.shiftKey);
    else return;
    e.preventDefault();
    e.stopPropagation();
  }
  function pasteInLine(e: ClipboardEvent) {
    const el = e.target as HTMLTextAreaElement;
    const text = e.clipboardData?.getData('text/plain') ?? '';
    if (!draft.value || el.selectionStart !== 0 || !text.startsWith('=')) return;
    e.preventDefault();
    el.setRangeText("'" + text, el.selectionStart, el.selectionEnd, 'end');
    draft.value.text = el.value;
  }
  function paste(e: ClipboardEvent) {
    const text = e.clipboardData?.getData('text/plain');
    if (!text || draft.value || !editable.value) return;
    e.preventDefault();
    e.stopPropagation();
    void pasteBlock(text, false);
  }
  function estimatedCells(text: string): number {
    let count = 0;
    for (let i = 0; i < text.length; i++) {
      const ch = text[i];
      if (ch === '\t' || ch === '\n') count++;
      if (count > 10000) return count;
    }
    return count + 1;
  }
  const pasteBlock = (text: string, formulas: boolean) => run(() => putBlock(text, formulas));
  function putBlock(text: string, formulas: boolean) {
    const { firstRow, firstColumn } = o.range.value;
    if (text.length > 64 * 1024 * 1024) throw Error('Choose a smaller block. Bulk paste supports up to 64 MB.');
    const large = text.length > 900000 || estimatedCells(text) > 10000,
      own = !isUsual(o.numbers());
    if (large && own)
      throw Error('Paste up to 10,000 cells, or choose the usual form of numbers in File → Settings of this file first.');
    const lines = large ? [] : pasted(text);
    // A block that goes on below or beside the used part of an Excel file makes the sheet larger.
    const beyond =
      growing() &&
      !!state.value &&
      (firstRow + lines.length - 1 > (state.value.rows ?? Infinity) ||
        firstColumn + Math.max(...lines.map((l) => l.length)) - 1 > (state.value.columns ?? Infinity));
    if (large || beyond) {
      const block = own ? plainBlock(lines, formulas, o.numbers()) : text;
      return update('change', { operation: 'paste', row: firstRow, column: firstColumn, text: block, formulas });
    }
    return change(
      lines.flatMap((fields, i) =>
        fields.map((value, j) => ({
          row: firstRow + i,
          column: firstColumn + j,
          ...(formulas && value.startsWith('=') ? typed(value, true) : readTyped(value, false, o.numbers())),
        })),
      ),
    );
  }
  /** Whether a pasted block can become a working copy of its own. Larger files and others take it as typed cells. */
  const growing = () => /\.xls[xm]$/i.test(o.file.name) && !state.value?.large;
  /** Writes the parts of split texts from the first selected cell on, also past the last column. */
  const putParts = (
    parts: string[][],
    read = (value: string, _column: number, _row: number): Partial<Edit> => readTyped(value, false, o.numbers()),
  ) =>
    run(() => {
      const { firstRow, firstColumn } = o.range.value;
      const from = parts.findIndex((p) => p.length),
        lines = parts.slice(from);
      const wide = Math.max(...lines.map((l) => l.length));
      if (firstColumn + wide - 1 > (state.value?.columns ?? Infinity) && growing()) {
        const text = plainBlock(lines, false, o.numbers());
        return update('change', { operation: 'paste', row: firstRow + from, column: firstColumn, text, formulas: false });
      }
      return change(
        lines.flatMap((l, i) =>
          l.map((value, j) => ({ row: firstRow + from + i, column: firstColumn + j, ...read(value, j, i) })),
        ),
      );
    });
  const layout = (step: Record<string, unknown>, edits: Edit[] = []) =>
    run(
      () => update('change', { operation: 'layout', step, ...(edits.length ? { view: true, edits } : {}) }),
      false,
      // A chart or a picture may lie far from the selected cell.
      step.op === 'chart' || step.op === 'picture',
    );
  function block(firstRow: number, fn: (row: number, column: number) => Partial<Edit>) {
    const { firstColumn, lastColumn, lastRow } = o.range.value;
    if (firstRow > lastRow) throw Error('Select a starting cell and at least one row below it.');
    if ((lastColumn - firstColumn + 1) * (lastRow - firstRow + 1) > 10000) throw Error('Choose up to 10,000 cells.');
    const edits: Edit[] = [];
    for (let r = firstRow; r <= lastRow; r++)
      for (let c = firstColumn; c <= lastColumn; c++) edits.push({ row: r, column: c, ...fn(r, c) });
    return change(edits);
  }
  const clear = () => run(() => block(o.range.value.firstRow, () => typed('', false)));
  const format = (style: StyleOf) =>
    run(async () => {
      const area = { ...o.range.value };
      if (typeof style !== 'function') return block(area.firstRow, () => ({ style }));
      const edits: Edit[] = [];
      if ((area.lastColumn - area.firstColumn + 1) * (area.lastRow - area.firstRow + 1) > 10000)
        throw Error('Choose up to 10,000 cells.');
      for (let row = area.firstRow; row <= area.lastRow; row++)
        for (let column = area.firstColumn; column <= area.lastColumn; column++) {
          const own = style(row, column, area);
          if (Object.keys(own).length) edits.push({ row, column, style: own });
        }
      if (edits.length) await change(edits);
    });
  async function fill(series = false) {
    await run(async () => {
      const { firstRow, firstColumn, lastColumn, lastRow } = o.range.value;
      if (firstRow >= lastRow) throw Error('Select the starting cell and at least one row below it.');
      if (lastColumn - firstColumn >= 256) throw Error('Choose fewer columns.');
      const cellCount = (lastColumn - firstColumn + 1) * (lastRow - firstRow);
      if (cellCount > 10000) {
        await update('change', { operation: 'fill', range: o.range.value, series });
        return;
      }
      const seeds = new Map<number, Field>();
      for (let column = firstColumn; column <= lastColumn; column++) {
        const field = await o.ask<Field>('cell', { row: firstRow, column });
        if (!field) throw Error('Select a starting cell.');
        seeds.set(column, field);
      }
      await block(firstRow + 1, (row, col) => {
        const { cell, style } = seeds.get(col)!;
        const n = row - firstRow;
        const data = series
          ? typed(nextValue(cell.raw, n), false)
          : cell.formula
            ? typed('=' + shifted(cell.formula, n), true)
            : cell.kind === 'text' && cell.raw
              ? { kind: 'text' as const, value: cell.raw }
              : typed(cell.raw, false);
        return style ? { ...data, style } : data;
      });
    });
  }
  async function undo(redo = false) {
    if (draft.value || !(redo ? state.value?.canRedo : state.value?.canUndo)) return;
    await run(() => update('history', { act: redo ? 'redo' : 'undo' }));
    await nextTick();
    o.grid.value?.focus();
  }
  /** An edit that is just finishing must not swallow a save. A long fill and a save under way still do. */
  let saving = false;
  const settled = () =>
    new Promise<void>((resolve) => {
      if (!changing.value || saving || progress.value) return resolve();
      const stop = watch([changing, progress], () => {
        if (changing.value && !progress.value) return;
        stop();
        resolve();
      });
    });
  async function save(original = false) {
    // Without this the same cell would be written a second time, and take two steps to undo.
    await writing?.catch(() => {});
    await settled();
    if (saving || !alive) return false;
    saving = true;
    try {
      return await write(original);
    } finally {
      saving = false;
      if (alive && document.activeElement === document.body) o.grid.value?.focus();
    }
  }
  async function write(original: boolean) {
    replace.value = false;
    if (locked.value || !(await commit()) || !state.value?.changes) return false;
    let saved = false;
    await run(async () => {
      const name = original
        ? o.file.name
        : o.file.name.replace(/\.[^.]+$/, '') + '-copy.' + (/\.xlsm$/i.test(o.file.name) ? 'xlsm' : 'xlsx');
      const chosen = await call('pickSave', { name });
      if (!chosen || !alive) return;
      // As in Excel, a copy never holds results that wait.
      if (state.value?.waiting) await update('change', { operation: 'calculate' });
      const reply = await o.ask<{ bytes: number; file?: OpenedFile; copy?: OpenedFile; pending?: number }>(
        'save',
        { replace: original },
        chosen.grant,
      );
      if (!reply?.bytes || (original && !reply.file)) throw Error('The saved copy could not be confirmed.');
      clearRecovery();
      for (const n of attempted) keep(n);
      if (reply.file && original) {
        o.replaced(reply.file);
        saved = true;
        return;
      }
      const status = await o.ask<State>('history', { act: 'saved' });
      if (status) state.value = status;
      saved = true;
      if (reply.copy) o.copied?.(reply.copy);
      o.message.value = 'Saved a checked workbook copy. Your original is unchanged.';
      if (reply.pending) o.message.value += ' Some saved results may be out of date until Excel recalculates them.';
    });
    return saved;
  }
  function key(e: KeyboardEvent) {
    if (e.defaultPrevented || e.isComposing || e.target !== e.currentTarget || !editable.value || locked.value) return;
    const cmd = e.metaKey || e.ctrlKey,
      k = e.key.toLowerCase();
    if (cmd && (k === 'z' || k === 'y')) void undo(k === 'y' || e.shiftKey);
    else if (cmd && k === 's') void save();
    else if (cmd && k === 'd') void fill();
    else if (!cmd && !e.altKey) {
      if (e.key === 'F2' || e.key === 'Enter') void begin(undefined, e.key === 'Enter');
      else if (e.key === 'Delete' || e.key === 'Backspace') void clear();
      else if (e.key.length === 1 && !(e.shiftKey && e.key === ' ')) void begin(e.key);
      else return;
    } else return;
    e.preventDefault();
    e.stopPropagation();
  }
  const saveTab = () => save();
  // The comparison and workbook share a tab. While both are mounted a
  // workbook-only save cannot safely dismiss unsaved review decisions.
  let review: (() => boolean) | undefined;
  const guard = () => dirty() || !!review?.();
  function embedding(embedded: boolean) {
    if (!o.id || !alive) return;
    const previous = unsaved.get(o.id);
    review = embedded && previous !== guard ? previous : undefined;
    unsaved.set(o.id, guard);
    if (embedded) savers.delete(o.id);
    else savers.set(o.id, saveTab);
  }
  embedding(false);
  useShortcuts({ save: () => void save(), 'save-as': () => void save(), undo: () => void undo(), redo: () => void undo(true) });
  onBeforeUnmount(() => {
    alive = changing.value = false;
    clearTimeout(recovery);
    if (o.id && unsaved.get(o.id) === guard) unsaved.delete(o.id);
    if (o.id && savers.get(o.id) === saveTab) savers.delete(o.id);
    if (!recovered.value && !losing) for (const n of attempted) keep(n);
  });
  return {
    embedding,
    progress,
    cancelFill: () => {
      stopFill = true;
    },
    state,
    line,
    draft,
    changing,
    replace,
    recovered,
    recoveryError,
    copyLook,
    editable,
    locked,
    label,
    load,
    lost,
    checkpoint,
    clearRecovery,
    restore,
    run,
    update,
    change,
    begin,
    cancel,
    commit,
    lineKey,
    pasteInLine,
    paste,
    pasteBlock,
    putParts,
    clear,
    format,
    fill,
    layout,
    undo,
    save,
    key,
  };
}
