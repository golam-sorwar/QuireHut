import type { StyleOf } from './borders';
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch, useTemplateRef } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { AppError, call } from '@/lib/bridge';
import { unsaved, savers, notify } from '@/lib/store';
import { modals, useShortcuts, useVisible } from '@/lib/shortcuts';
import type { Highlight } from './highlight';
import { readFailure } from './read';
import { address, type SheetView } from './view';
import { lastCell } from './room';
import { useWorkbookDraft } from './draft';
import { createEditor, type LayoutStep } from './edit';

export function useEditing(getView: () => SheetView, replaced: (file: OpenedFile) => void) {
  const active = ref(false),
    saving = ref(false),
    warning = ref(''),
    notice = ref(''),
    dialog = ref<'replace' | 'discard'>();
  const line = useTemplateRef<HTMLTextAreaElement>('line');
  const visible = useVisible();
  const editor = shallowRef(createEditor(getView()));
  const draft = ref<{ row: number; column: number; initial: string; text: string }>();
  const excel = computed(() => /\.xls[xm]$/i.test(getView().file?.name ?? ''));
  const enabled = computed(() => {
    const v = getView();
    return (
      !v.table &&
      !v.book.sheets.some((s) => s.hidden && s.name === v.sheet.name) &&
      !!v.file &&
      (excel.value || /\.[ct]sv$/i.test(v.file.name)) &&
      (!v.order || !!v.rows.length)
    );
  });
  const { recovered, checking, recoveryError, restore, clear: clearDraft } = useWorkbookDraft(getView, editor, active);
  const busy = computed(() => saving.value || editor.value.pending || checking.value);
  const guard = () =>
    saving.value || editor.value.pending || editor.value.dirty || (!!draft.value && draft.value.initial !== draft.value.text);
  const modified = computed(() => !!editor.value.count || !!draft.value);
  const imported = computed(() => getView().sheet.rows.some((r) => r.cells.some((c) => c.formula !== null)));
  const state = computed(() =>
    saving.value
      ? 'Saving…'
      : editor.value.pending
        ? 'Calculating…'
        : guard()
          ? 'Unsaved changes'
          : editor.value.count
            ? 'Copy saved'
            : active.value
              ? 'Editing'
              : 'Read only',
  );
  const id = getView().id;
  const old = unsaved.get(id),
    previous = savers.get(id);
  let alive = true;
  function connect(view: SheetView) {
    view.protectedEdits = guard;
  }
  connect(getView());
  watch(getView, (view) => {
    editor.value = createEditor(view);
    connect(view);
    draft.value = undefined;
    warning.value = notice.value = '';
    active.value = false;
  });
  watch(
    () => getView().table,
    () => {
      active.value = false;
    },
  );
  const needsSave = () => guard() || !!old?.();
  watch(
    () => getView().compare,
    (comparison) => {
      if (!comparison)
        void nextTick(() => {
          if (alive) unsaved.set(id, needsSave);
        });
    },
  );
  const saveTab = () => save();
  unsaved.set(id, needsSave);
  savers.set(id, saveTab);
  onBeforeUnmount(() => {
    alive = false;
    if (unsaved.get(id) === needsSave) {
      if (old) unsaved.set(id, old);
      else unsaved.delete(id);
    }
    if (savers.get(id) === saveTab) {
      if (previous) savers.set(id, previous);
      else savers.delete(id);
    }
  });
  function report(e: unknown) {
    warning.value =
      e instanceof AppError && 'detail' in e.info
        ? e.info.detail
        : e instanceof Error && !(e instanceof AppError)
          ? e.message
          : readFailure(e);
  }
  function start() {
    if (!enabled.value || busy.value || recovered.value) return false;
    const v = getView();
    if (v.panel !== 'highlight') v.panel = null;
    active.value = true;
    notice.value = warning.value = '';
    return true;
  }
  function enter() {
    if (start()) void nextTick(() => getView().grid?.focus());
  }
  const end = lastCell();
  watch(() => getView().selection, end.left);
  function begin(text?: string, goingOn = text !== undefined) {
    if (draft.value || !start()) return;
    const v = getView();
    const { firstRow: row, firstColumn: column } = v.selection;
    const stopped = goingOn && end.refuses(row, column);
    if (stopped) return void (warning.value = stopped);
    try {
      const inside = row <= v.rows.length && column <= v.columns.length;
      const p = inside ? editor.value.position(row, column) : undefined;
      const cell = p && v.cell(p.row, p.column);
      const raw = cell?.raw ?? '';
      // F2 on imported literal text must not turn it into executable input.
      const initial = cell?.formula ? '=' + cell.formula : cell?.kind === 'text' && /^[=']/.test(raw) ? "'" + raw : raw;
      draft.value = { row, column, initial, text: text ?? initial };
      void nextTick(() => {
        if (!draft.value || !visible.value || modals.open) return;
        line.value?.focus();
        line.value?.setSelectionRange(draft.value.text.length, draft.value.text.length);
      });
    } catch (e) {
      report(e);
    }
  }
  function cancel() {
    draft.value = undefined;
    warning.value = '';
    void nextTick(() => getView().grid?.focus());
  }
  async function commit(move?: 'Enter' | 'Tab', back = false) {
    const d = draft.value;
    if (!d) return true;
    if (busy.value) return false;
    warning.value = '';
    const v = getView();
    try {
      if (d.text !== d.initial) await editor.value.set(d.row, d.column, d.text);
      if (!alive || v !== getView()) return false;
      draft.value = undefined;
      await nextTick();
      const n = back ? -1 : 1;
      if (move) {
        v.grid?.select(d.row + (move === 'Enter' ? n : 0), d.column + (move === 'Tab' ? n : 0));
        const stopped = end.stay(d, v.selection, move, back, !!v.order);
        if (stopped) notice.value = stopped;
      }
      v.grid?.focus();
      return true;
    } catch (e) {
      report(e);
      if (visible.value && !modals.open) line.value?.focus();
      return false;
    }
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
    if (!draft.value) return;
    const text = e.clipboardData?.getData('text/plain') ?? '';
    const el = e.target as HTMLTextAreaElement;
    if (el.selectionStart === 0 && text.startsWith('=')) {
      e.preventDefault();
      el.setRangeText("'" + text, el.selectionStart, el.selectionEnd, 'end');
      draft.value.text = el.value;
    }
  }
  async function act(run: () => void | Promise<void>) {
    if (draft.value || !start()) return;
    try {
      await run();
    } catch (e) {
      report(e);
    }
  }
  function paste(e: ClipboardEvent) {
    if (!enabled.value || !e.clipboardData || draft.value) return;
    const text = e.clipboardData.getData('text/plain');
    if (!text) return;
    e.preventDefault();
    e.stopPropagation();
    const { firstRow: r, firstColumn: c } = getView().selection;
    void act(() => editor.value.paste(text, r, c));
  }
  const fill = (series = false) => act(() => editor.value.fill(series));
  const format = (style: StyleOf) => act(() => editor.value.style(style));
  const layout = (step: LayoutStep) =>
    act(() => {
      editor.value.layout(step);
      void nextTick(() => getView().grid?.focus());
    });
  const highlight = (rule: Highlight) =>
    act(async () => {
      const count = await editor.value.highlight(rule);
      notice.value =
        'Highlighted ' +
        count.toLocaleString() +
        (count === 1 ? ' cell.' : ' cells.') +
        ' Colours stay fixed when values change.';
    });
  const clear = () => act(() => editor.value.clear());
  function undo(redo = false) {
    if (!busy.value && !draft.value) {
      notice.value = warning.value = '';
      if (redo) editor.value.redo();
      else editor.value.undo();
      getView().grid?.focus();
    }
  }
  function key(e: KeyboardEvent) {
    if (e.defaultPrevented || e.isComposing || e.target !== e.currentTarget || !enabled.value) return;
    if (draft.value) {
      line.value?.focus();
      return;
    }
    const cmd = e.ctrlKey || e.metaKey,
      k = e.key.toLowerCase();
    if (cmd && (k === 'z' || k === 'y')) undo(k === 'y' || e.shiftKey);
    else if (cmd && k === 'd') void fill();
    else if (cmd && k === 's') void save();
    else if (!cmd && !e.altKey) {
      if (e.key === 'F2' || e.key === 'Enter') begin(undefined, e.key === 'Enter');
      else if (e.key === 'Delete' || e.key === 'Backspace') void clear();
      else if (e.key.length === 1 && !(e.key === ' ' && e.shiftKey)) begin(e.key);
      else return;
    } else return;
    e.preventDefault();
    e.stopPropagation();
  }
  async function save(replace = false) {
    dialog.value = undefined;
    if (busy.value || !(await commit())) return false;
    const v = getView(),
      f = v.file,
      m = editor.value;
    if (!f || !m.count) {
      if (active.value) discard();
      v.panel = 'save';
      return false;
    }
    if (replace && !excel.value) return false;
    saving.value = true;
    notice.value = warning.value = '';
    try {
      const name = replace ? f.name : f.name.replace(/\.[^.]+$/, '') + '-copy.' + (/\.xlsm$/i.test(f.name) ? 'xlsm' : 'xlsx');
      const choice = await call('pickSave', { name });
      if (!choice || !alive || getView() !== v) return false;
      const answer = (await call('runTool', {
        kind: 'sheet.edit',
        handles: [f.handle],
        saveGrant: choice.grant,
        params: { ...m.params(), ...(replace ? { replace: true } : {}) },
      })) as { file?: OpenedFile; bytes: number; pending?: number; recalculated?: number };
      if (!alive || getView() !== v) return false;
      if (!answer?.bytes || (replace && !answer.file))
        throw Error('The saved workbook could not be confirmed. Check the file before continuing.');
      m.markSaved();
      clearDraft();
      if (replace && answer.file) {
        notice.value = 'Workbook saved. A backup is available in History.';
      } else notice.value = 'Saved a checked workbook copy. Your original is unchanged.';
      if (answer.recalculated) notice.value += ' Recalculated ' + answer.recalculated.toLocaleString() + ' formulas.';
      if (answer.pending)
        notice.value +=
          ' ' + answer.pending.toLocaleString() + ' saved results may be out of date until Excel recalculates them.';
      if (replace && answer.file) {
        notify(notice.value);
        replaced(answer.file);
      }
      return true;
    } catch (e) {
      report(e);
      return false;
    } finally {
      saving.value = false;
    }
  }
  function discard() {
    if (busy.value) return;
    dialog.value = undefined;
    draft.value = undefined;
    active.value = false;
    editor.value.discard();
    clearDraft();
    notice.value = warning.value = '';
    getView().panel = null;
    getView().grid?.focus();
  }
  function finish() {
    if (guard()) dialog.value = 'discard';
    else discard();
  }
  useShortcuts({ save: () => void save(), 'save-as': () => void save(), undo: () => undo(), redo: () => undo(true) });
  const editingAddress = computed(() => (draft.value ? address(getView(), draft.value.row, draft.value.column) : ''));
  async function extend(row: boolean) {
    const v = getView();
    if (v.order || !start()) return;
    try {
      const r = row ? (v.rows.at(-1) ?? 0) + 1 : 0,
        c = row ? 0 : (v.columns.at(-1) ?? 0) + 1;
      v.extend(r, c);
      await nextTick();
      v.grid?.select(row ? v.rows.length : v.selection.firstRow, row ? v.selection.firstColumn : v.columns.length);
      v.grid?.focus();
      notice.value = 'Enter a value in the new cells to include them in your copy.';
    } catch (e) {
      report(e);
    }
  }
  return {
    extend,
    recovered,
    recoveryError,
    restore,
    clearDraft,
    editor,
    draft,
    active,
    busy,
    notice,
    warning,
    dialog,
    excel,
    enabled,
    modified,
    state,
    imported,
    editingAddress,
    enter,
    begin,
    cancel,
    commit,
    lineKey,
    pasteInLine,
    paste,
    key,
    undo,
    save,
    discard,
    finish,
    fill,
    format,
    layout,
    highlight,
    clear,
  };
}
