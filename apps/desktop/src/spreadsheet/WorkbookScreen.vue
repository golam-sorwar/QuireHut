<script setup lang="ts">
import { computed, ref, shallowRef, watchEffect, watch, type Component } from 'vue';
import SendTo from '@/components/work/SendTo.vue';
import AddToNote from '@/notes/links/AddToNote.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import FormatCells from './FormatCells.vue';
import { useEditing } from './useEditing';
import WorkGrid from '@/components/grid/WorkGrid.vue';
import { columnName } from '@/components/grid/grid';
import AppIcon from '@/components/AppIcon.vue';
import StudioHeader from '@/components/work/StudioHeader.vue';
import SummaryPanel from './SummaryPanel.vue';
import { project, type Config, type Detail } from './summary';
import { headings } from './save';
import { readFailure } from './read';
import NoticeLine from '@/components/work/NoticeLine.vue';
import ReadingOptions from './ReadingOptions.vue';
import { address, totals, usedRows, type SheetView, type Panel } from './view';
import { defaultImportOptions, type DataImportOptions } from '@/lib/data';

const props = defineProps<{ view: SheetView }>();
const emit = defineEmits<{
  sheet: [name: string];
  read: [options: DataImportOptions];
  compare: [];
  replaced: [file: OpenedFile];
}>();
const {
  extend,
  recovered,
  recoveryError,
  restore: restoreDraft,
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
} = useEditing(
  () => props.view,
  (file) => emit('replaced', file),
);
const canReplace = computed(() => excel.value && editor.value.count > 0 && !draft.value && !busy.value);
function openSave() {
  if (modified.value) void save();
  else toggle('save');
}
function formatCells() {
  if (!active.value) enter();
  toggle('format');
}
function pickSheet(name: string) {
  if (name === props.view.sheet.name) return;
  if (props.view.protectedEdits?.()) {
    warning.value = 'Save a copy or finish editing before switching sheets.';
    return;
  }
  emit('sheet', name);
}
const look = computed(() => editor.value.appearance());
const copiedLook = shallowRef<ReturnType<typeof editor.value.appearance>>();
watch(
  () => props.view,
  () => {
    copiedLook.value = undefined;
  },
);
function copyLook() {
  copiedLook.value = { ...look.value };
  notice.value = 'Appearance copied. Select the destination cells, then choose Paste appearance.';
  warning.value = '';
}
const grid = shallowRef<InstanceType<typeof WorkGrid>>();
watchEffect(() => {
  props.view.grid = grid.value ?? null;
});
const panels = import.meta.glob<Component>('./{find,filter,clean,range,save}.vue', { eager: true, import: 'default' });
function toggle(panel: Panel) {
  if (busy.value || draft.value) {
    warning.value = 'Finish the current cell first.';
    return;
  }
  if (modified.value && panel !== 'format') {
    warning.value = 'Save a workbook copy and finish editing to use this tool.';
    return;
  }
  if (panel !== 'format') active.value = false;

  props.view.panel = props.view.panel === panel ? null : panel;
}
function currentCoords() {
  const v = props.view;
  const { firstRow, firstColumn, lastRow, lastColumn } = v.selection;
  return {
    r: v.rows[firstRow - 1] ?? 1,
    c: v.columns[firstColumn - 1] ?? 1,
    lastR: v.rows[lastRow - 1] ?? v.rows[firstRow - 1] ?? 1,
    lastC: v.columns[lastColumn - 1] ?? v.columns[firstColumn - 1] ?? 1,
    viewRow: firstRow,
    viewCol: firstColumn,
  };
}
const canLayout = computed(() => enabled.value && !props.view.order && !busy.value && !draft.value);
const contextMenu = computed(() => {
  const base = active.value ? [] : props.view.menu;
  if (!canLayout.value) return base;
  const { r, c, lastR, lastC, viewRow, viewCol } = currentCoords();
  return [
    ...base,
    { label: 'Insert row above', run: () => void layout({ op: 'insertRow', at: r }) },
    { label: 'Delete row', run: () => void layout({ op: 'deleteRow', at: r }) },
    { label: 'Insert column left', run: () => void layout({ op: 'insertColumn', at: c }) },
    { label: 'Delete column', run: () => void layout({ op: 'deleteColumn', at: c }) },
    { label: 'Hide row', run: () => void layout({ op: 'hideRow', at: r }) },
    { label: 'Unhide rows', run: () => void layout({ op: 'unhideRow' }) },
    { label: 'Hide column', run: () => void layout({ op: 'hideColumn', at: c }) },
    { label: 'Unhide columns', run: () => void layout({ op: 'unhideColumn' }) },
    {
      label: 'Freeze panes here',
      run: () => void layout({ op: 'freeze', rows: Math.max(0, viewRow - 1), columns: Math.max(0, viewCol - 1) }),
    },
    { label: 'Unfreeze panes', run: () => void layout({ op: 'unfreeze' }) },
    ...(r !== lastR || c !== lastC
      ? [
          {
            label: 'Merge selected cells',
            run: () => void layout({ op: 'merge', firstRow: r, lastRow: lastR, firstColumn: c, lastColumn: lastC }),
          },
        ]
      : []),
    ...(props.view.sheet.merged.length
      ? [
          {
            label: 'Unmerge cells',
            run: () => void layout({ op: 'unmerge', firstRow: r, lastRow: lastR, firstColumn: c, lastColumn: lastC }),
          },
        ]
      : []),
  ];
});
const dropdown = computed(() => {
  const { r, c } = currentCoords();
  return editor.value.dropdownAt(r, c);
});
function chooseDropdown(event: Event) {
  const value = (event.target as HTMLSelectElement).value;
  const { viewRow, viewCol } = currentCoords();
  void Promise.resolve()
    .then(() => editor.value.set(viewRow, viewCol, value, false))
    .catch((e) => {
      warning.value = e instanceof Error ? e.message : String(e);
    });
}
const menus = computed(() => {
  const { r, c, lastR, lastC, viewRow, viewCol } = currentCoords();
  return {
    File: [
      { label: 'Save a copy', run: openSave },
      ...(canReplace.value
        ? [
            {
              label: 'Replace this file…',
              run: () => {
                dialog.value = 'replace';
              },
            },
          ]
        : []),
    ],
    Edit: enabled.value
      ? [
          { label: 'Edit cell (F2)', run: () => begin() },
          { label: 'Undo', disabled: !editor.value.canUndo, run: () => undo() },
          { label: 'Redo', disabled: !editor.value.canRedo, run: () => undo(true) },
          { label: 'Fill down', run: () => void fill() },
          { label: 'Fill series', run: () => void fill(true) },
          { label: 'Clear selected cells', run: () => void clear() },
        ]
      : [],
    Insert:
      enabled.value && !props.view.order
        ? [
            { label: 'Insert row above', disabled: !canLayout.value, run: () => void layout({ op: 'insertRow', at: r }) },
            { label: 'Delete row', disabled: !canLayout.value, run: () => void layout({ op: 'deleteRow', at: r }) },
            { label: 'Insert column left', disabled: !canLayout.value, run: () => void layout({ op: 'insertColumn', at: c }) },
            { label: 'Delete column', disabled: !canLayout.value, run: () => void layout({ op: 'deleteColumn', at: c }) },
            { label: 'Add row at bottom', disabled: busy.value || !!draft.value, run: () => void extend(true) },
            { label: 'Add column at right', disabled: busy.value || !!draft.value, run: () => void extend(false) },
            { label: 'Hide row', disabled: !canLayout.value, run: () => void layout({ op: 'hideRow', at: r }) },
            { label: 'Unhide rows', disabled: !canLayout.value, run: () => void layout({ op: 'unhideRow' }) },
            { label: 'Hide column', disabled: !canLayout.value, run: () => void layout({ op: 'hideColumn', at: c }) },
            { label: 'Unhide columns', disabled: !canLayout.value, run: () => void layout({ op: 'unhideColumn' }) },
            {
              label: 'Freeze panes here',
              disabled: !canLayout.value,
              run: () => void layout({ op: 'freeze', rows: Math.max(0, viewRow - 1), columns: Math.max(0, viewCol - 1) }),
            },
            { label: 'Unfreeze panes', disabled: !canLayout.value, run: () => void layout({ op: 'unfreeze' }) },
            {
              label: 'Merge selected cells',
              disabled: !canLayout.value || (r === lastR && c === lastC),
              run: () => void layout({ op: 'merge', firstRow: r, lastRow: lastR, firstColumn: c, lastColumn: lastC }),
            },
            {
              label: 'Unmerge cells',
              disabled: !canLayout.value || !props.view.sheet.merged.length,
              run: () => void layout({ op: 'unmerge', firstRow: r, lastRow: lastR, firstColumn: c, lastColumn: lastC }),
            },
          ]
        : [],
    Format: enabled.value ? [{ label: 'Format cells', run: formatCells }] : [],
    View: [
      { label: 'Find', run: () => toggle('find') },
      { label: 'Fit sheet to 100%', run: () => (props.view.zoom = 100) },
      { label: 'How was this read?', run: () => toggle('read') },
    ],
    Data: [
      { label: 'Filter and sort', run: () => toggle('filter') },
      { label: 'Summary', run: () => toggle('summary') },
      { label: 'Chart', run: () => toggle('chart') },
      { label: 'Clean', run: () => toggle('clean') },
      { label: 'Compare', run: () => toggle('range') },
    ],
  };
});
const config = shallowRef<Config>();
const summaryLabels = computed(() => headings(props.view));
const before = shallowRef<{ order: number[] | null; current: number[] }>();
const summaryError = ref('');
watch([() => props.view, () => props.view.table, () => props.view.heading], () => {
  config.value = undefined;
  before.value = undefined;
  summaryError.value = '';
});
watch(
  () => props.view.order,
  (order) => {
    if (before.value?.current !== order) before.value = undefined;
  },
);
const calculate: import('./summary').Compute = async (config, calculated, saveGrant) => {
  const view = props.view;
  if (!view.file || view.table || view.heading !== 1) return;
  const sourceRows = view.rows.filter((r) => r > view.heading);
  const { call } = await import('@/lib/bridge');
  try {
    return (await call('runTool', {
      kind: saveGrant ? 'table.xlsx' : 'table.summary',
      handles: [view.file.handle],
      params: {
        config,
        calculated,
        sourceRows,
        options: {
          ...defaultImportOptions(),
          delimiter: view.sheet.delimiter,
          encoding: view.sheet.encoding.toLowerCase(),
          dateConvention: view.sheet.dateConvention,
          headerRow: 0,
        },
      },
      saveGrant,
    })) as import('./summary').Aggregate;
  } finally {
    await call('runTool', { kind: 'table.close', handles: [view.file.handle], params: {} }).catch(() => {});
  }
};
async function summarize(c: Config) {
  const result = await project(props.view, c);
  if (!Array.isArray(result)) return result;
}
async function drill(detail: Detail) {
  const v = props.view,
    rows = v.rows;
  try {
    const result = await project(v, detail.config, detail);
    if (!Array.isArray(result) || v !== props.view || rows !== v.rows || v.panel !== 'summary') return;
    const current = [...rows.filter((r) => r <= v.heading), ...result];
    before.value = { order: v.order, current };
    v.order = current;
    v.panel = null;
    v.grid?.select(1, 1);
    v.grid?.focus();
  } catch (e) {
    summaryError.value = readFailure(e);
  }
}
function restore() {
  if (!before.value) return;
  props.view.order = before.value.order;
  before.value = undefined;
  props.view.panel = 'summary';
}
const notices = computed(() => [...new Set([...props.view.sheet.notices, ...props.view.book.notices])]);
const stats = computed(() => totals(props.view));
const count = computed(() => {
  const { rows, allRows } = props.view;
  const total = usedRows(props.view);
  return (
    (rows === allRows ? '' : usedRows(props.view, true).toLocaleString() + ' of ') +
    total.toLocaleString() +
    (total === 1 ? ' row' : ' rows')
  );
});
const selected = computed(() => {
  const view = props.view;
  const { firstRow, firstColumn, lastRow, lastColumn } = view.selection;
  const r = view.rows[firstRow - 1] ?? 1,
    c = view.columns[firstColumn - 1] ?? 1;
  const cell = view.cell(r, c);
  const value = cell?.formula ? '=' + cell.formula.replace(/^=/, '') : (cell?.text ?? '');
  const begin = address(view, firstRow, firstColumn),
    end = address(view, lastRow, lastColumn);
  const merged = view.sheet.merged.find(([top, left, bottom, right]) => r >= top && r <= bottom && c >= left && c <= right);
  return {
    address: begin === end ? begin : begin + ':' + end,
    value,
    lines: value.split(/\r\n?|\n/, 3).length,
    // A continuation of a shared formula can have an empty expression.
    noResult: cell?.formula != null && !cell.text && cell.doubtful,
    merged: merged ? columnName(merged[1]) + merged[0] + ':' + columnName(merged[3]) + merged[2] : '',
  };
});
function cell(r: number, c: number) {
  const view = props.view;
  return view.text(view.rows[r - 1]!, view.columns[c - 1]!);
}
function selectionRows() {
  const { firstRow, firstColumn, lastRow, lastColumn } = props.view.selection;
  const width = lastColumn - firstColumn + 1,
    height = lastRow - firstRow + 1;
  if (width > 16 || height > 100 || width * height > 1000) return;
  return Array.from({ length: height }, (_, i) => Array.from({ length: width }, (_, j) => cell(firstRow + i, firstColumn + j)));
}
const sample = computed(() => {
  const { firstRow, firstColumn, lastRow, lastColumn } = props.view.selection;
  return Array.from({ length: Math.min(2, lastRow - firstRow + 1) }, (_, i) =>
    Array.from({ length: Math.min(3, lastColumn - firstColumn + 1) }, (_, j) =>
      cell(firstRow + i, firstColumn + j).slice(0, 200),
    ),
  );
});
function style(r: number, c: number) {
  const view = props.view;
  const row = view.rows[r - 1]!,
    col = view.columns[c - 1]!;
  const data = view.cell(row, col);
  const look = {
    ...view.sheet.looks[data?.look ?? -1],
    ...editor.value.lookup(row, col)?.style,
    ...editor.value.colourStyle(row, col),
  };
  const colour = (s?: string | null) => (s && /^#[a-f0-9]{6}$/i.test(s) ? s : undefined);
  return {
    fontWeight: (editor.value.lookup(row, col)?.style?.bold ?? (look?.bold || row === view.heading)) ? 600 : 400,
    whiteSpace: look.wrap ? 'pre-wrap' : undefined,
    overflowWrap: look.wrap ? 'anywhere' : undefined,
    boxShadow: look.border ? 'inset 0 0 0 1px currentColor' : undefined,
    fontStyle: look?.italic ? 'italic' : undefined,
    fontFamily: look?.font && /^[\p{L}\p{N} -]{1,80}$/u.test(look.font) ? look.font : undefined,
    fontSize: look?.size ? Math.max(10, Math.min(96, Math.round((look.size * view.zoom) / 100))) + 'px' : undefined,
    color: colour(look?.colour) ?? (look?.fill ? '#1b263b' : undefined),
    backgroundColor: colour(look?.fill) ?? (look?.colour ? '#ffffff' : undefined),
    textAlign: look?.align === 'center' ? 'center' : look?.align === 'right' || data?.kind === 'number' ? 'right' : 'left',
    outline: view.mark?.(row, col) ? '2px solid var(--warn)' : undefined,
  } as const;
}
function sheetKey(e: KeyboardEvent, index: number) {
  const tabs = props.view.book.sheets;
  const next =
    e.key === 'Home'
      ? 0
      : e.key === 'End'
        ? tabs.length - 1
        : e.key === 'ArrowRight'
          ? (index + 1) % tabs.length
          : e.key === 'ArrowLeft'
            ? (index + tabs.length - 1) % tabs.length
            : null;
  if (next === null) return;
  e.preventDefault();
  (e.currentTarget as HTMLElement).parentElement?.querySelectorAll('button')[next]?.focus();
  pickSheet(tabs[next]!.name);
}
</script>
<template>
  <StudioHeader kind="sheet" :name="view.book.name" :state="state" :menus="menus">
    <template #actions>
      <button v-if="enabled" class="btn" :disabled="busy" @click="active ? finish() : enter()">
        {{ active ? 'Finish editing' : 'Edit cells' }}
      </button>
      <button v-if="!active" class="btn" @click="toggle('range')"><AppIcon name="compare" :size="16" />Compare</button>
      <button class="btn primary" :disabled="busy" @click="openSave"><AppIcon name="save" :size="16" />Save a copy</button>
    </template>
    <template #toolbar>
      <template v-if="active">
        <button class="btn quiet" :disabled="busy || !!draft || !editor.canUndo" @click="undo()">Undo</button>
        <button class="btn quiet" :disabled="busy || !!draft || !editor.canRedo" @click="undo(true)">Redo</button>
        <span class="separator" />
        <button class="btn quiet" :disabled="busy || !!draft" @click="begin()">Edit cell</button>
        <button class="btn quiet" :disabled="busy || !!draft" @click="fill()">Fill down</button>
        <button class="btn quiet" :disabled="busy || !!draft" @click="fill(true)">Fill series</button>
        <button class="btn quiet" :disabled="busy || !!draft" @click="clear()">Clear cells</button>
        <button class="btn quiet" :disabled="busy || !!draft" :aria-pressed="view.panel === 'format'" @click="formatCells">
          Format
        </button>
        <span class="separator" />
      </template>
      <template v-else>
        <button class="icon-btn" title="Zoom out" aria-label="Zoom out" :disabled="view.zoom <= 70" @click="view.zoom -= 10">
          <AppIcon name="minus" :size="16" />
        </button>
        <button class="btn quiet" title="Reset zoom" @click="view.zoom = 100">{{ view.zoom }}%</button>
        <button class="icon-btn" title="Zoom in" aria-label="Zoom in" :disabled="view.zoom >= 200" @click="view.zoom += 10">
          <AppIcon name="plus" :size="16" />
        </button>
        <span class="separator" />
        <button class="btn quiet" :aria-pressed="view.panel === 'filter'" @click="toggle('filter')">Filter</button>
        <button v-if="view.columns.length" class="btn quiet" :aria-pressed="view.panel === 'summary'" @click="toggle('summary')">
          <AppIcon name="table" :size="16" />Summary
        </button>
        <button v-if="view.columns.length" class="btn quiet" :aria-pressed="view.panel === 'chart'" @click="toggle('chart')">
          <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M1 14h14M4 12V6m4 6V2m4 10V4" stroke="currentColor" fill="none" /></svg
          >Chart
        </button>
        <button class="btn quiet" :aria-pressed="view.panel === 'clean'" @click="toggle('clean')">Clean</button>
        <button v-if="before" class="btn" @click="restore">Back to summary</button>
        <div class="grow" />
        <button class="btn quiet" :aria-pressed="view.panel === 'find'" @click="toggle('find')">
          <AppIcon name="search" :size="16" />Find
        </button>
      </template>
    </template>
  </StudioHeader>
  <div class="line">
    <output class="address clip" :title="selected.address">{{ editingAddress || selected.address }}</output>
    <i aria-hidden="true" class="muted">ƒx</i>
    <textarea
      ref="line"
      aria-label="Value or formula"
      class="value"
      :rows="draft ? Math.min(3, draft.text.split('\n').length) : selected.lines"
      :value="draft?.text ?? selected.value"
      wrap="off"
      :readonly="!draft || busy"
      @click="active && !draft && begin()"
      @dblclick="enabled && !draft && begin()"
      @input="draft && (draft.text = ($event.target as HTMLTextAreaElement).value)"
      @paste="pasteInLine"
      @keydown="draft && lineKey($event)"
    />
    <select
      v-if="dropdown && !draft"
      class="input"
      aria-label="Choose cell value"
      :disabled="busy"
      :value="selected.value"
      @change="chooseDropdown"
    >
      <option value="" disabled>Choose a value</option>
      <option v-for="item in dropdown" :key="item" :value="item">{{ item }}</option>
    </select>
    <template v-if="draft"
      ><button type="button" class="btn primary" :disabled="busy" @click="commit()">Apply</button
      ><button type="button" class="btn" :disabled="busy" @click="cancel">Cancel</button></template
    >
    <AddToNote
      v-if="view.file && !view.table && !active && view.rows.length && view.columns.length"
      :file="view.file"
      :sheet="view.sheet.name"
      :cells="selected.address"
      :sample="sample"
      :reading="
        view.sheet.delimiter ? { delimiter: view.sheet.delimiter, encoding: view.sheet.encoding.toLowerCase() } : undefined
      "
      :can-link-table="!view.sort && !view.filter && !view.order"
    />
    <SendTo
      v-if="view.file && !view.table && !active && view.rows.length && view.columns.length"
      :file="view.file"
      :sheet="view.sheet.name"
      :cells="selected.address"
      :rows="selectionRows"
      :reading="
        view.sheet.delimiter ? { delimiter: view.sheet.delimiter, encoding: view.sheet.encoding.toLowerCase() } : undefined
      "
      :can-link-table="!view.sort && !view.filter && !view.order"
    />
    <SendTo
      v-else-if="view.table && view.rows.length && view.columns.length"
      :title="view.sheet.name + ' ' + selected.address"
      :table="selectionRows"
    />
    <span v-if="selected.merged" class="hint">Merged {{ selected.merged }}</span>
    <button
      type="button"
      class="btn quiet"
      v-if="!active"
      aria-label="How was this read?"
      :aria-expanded="view.panel === 'read'"
      @click="toggle('read')"
    >
      <AppIcon name="info" :size="16" /> How was this read?
    </button>
  </div>
  <div class="messages scroll">
    <p v-if="active && recoveryError" class="edit-hint" role="status">{{ recoveryError }}</p>
    <p class="edit-hint" v-if="warning" role="alert">{{ warning }}</p>
    <p class="edit-hint" v-if="notice" role="status">{{ notice }}</p>
    <p class="edit-hint" v-if="active && !warning && !notice">
      <template v-if="draft?.text.startsWith('=')"
        >Try =SUM(A2:A8), =ROUND(B2*C2, 2) or =AVERAGE(A2:A8). Press Enter to calculate.</template
      >
      <template v-else-if="draft"
        >Enter applies. Tab moves across. Escape cancels. Start with = for a formula or ' for literal text.</template
      >
      <template v-else-if="editor.count && imported"
        >Imported formulas are protected. Their saved results can be out of date until Excel recalculates the copy.</template
      >
      <template v-else-if="editor.layoutSteps.length"
        >{{ editor.layoutSteps.length.toLocaleString() }} layout
        {{ editor.layoutSteps.length === 1 ? 'change' : 'changes' }} shown live. Use Undo or Save a copy to keep them.</template
      >
      <template v-else-if="editor.count"
        >{{ editor.count.toLocaleString() }} changed {{ editor.count === 1 ? 'cell' : 'cells' }}. Save a copy keeps all rows in
        their original order.</template
      >
      <template v-else
        >Type to replace or press F2 to edit. Paste a block or drag the corner down to fill. Pasted formulas stay text.</template
      >
    </p>
    <p v-if="summaryError" role="alert">{{ summaryError }}</p>
    <div v-if="!active && (view.filter || view.sort)" class="row wrap applied">
      <template v-if="view.filter"
        ><span class="clip grow">{{ view.filter.label }}</span
        ><button type="button" class="btn quiet" @click="view.filter.clear">Clear</button></template
      >
      <template v-if="view.sort"
        ><span class="clip grow">{{ view.sort.label }}</span
        ><button type="button" class="btn quiet" @click="view.sort.clear">Original order</button></template
      >
    </div>
    <div v-if="!active && !view.confirmed && !view.table" class="row wrap check">
      <p>Row {{ view.heading }} looks like the heading.</p>
      <button class="btn" type="button" @click="view.confirmed = true">Use row {{ view.heading }}</button>
      <button class="btn quiet" type="button" @click="view.panel = 'read'">Choose another</button>
    </div>
    <NoticeLine
      v-if="!active && selected.noResult"
      tone="check"
      message="This formula has no saved result."
      :action="{ label: 'Details', run: () => (view.panel = 'read') }"
    />
    <NoticeLine
      v-else-if="!active && notices.length && view.panel !== 'read'"
      tone="check"
      :message="notices[0]!"
      :action="{ label: 'Details', run: () => (view.panel = 'read') }"
    />
  </div>
  <div class="work">
    <div class="surface">
      <WorkGrid
        v-if="view.rows.length && view.columns.length"
        ref="grid"
        :key="view.sheet.name"
        :label="view.sheet.name"
        :rows="view.rows.length"
        :columns="view.columns.length"
        :row-label="(r) => String(view.rows[r - 1])"
        :column-label="(c) => columnName(view.columns[c - 1]!)"
        :cell="cell"
        :widths="view.widths"
        :zoom="view.zoom"
        :frozen-rows="view.sheet.frozenRows"
        :frozen-columns="view.sheet.frozenColumns"
        :menu="contextMenu"
        :inert="!!draft || busy"
        :editable="active"
        @keydown="key"
        @dblclick="enabled && ($event.target as HTMLElement).closest('[role=gridcell]') && begin()"
        @paste="paste"
        @fill="fill()"
        v-model:selection="view.selection"
        @copy="
          (event) => {
            if (view.copy) {
              event.preventDefault();
              view.copy();
            }
          }
        "
      >
        <template #cell="{ row, column, text }"
          ><span
            class="entry clip"
            :class="{ painted: active && !!editor.lookup(view.rows[row - 1]!, view.columns[column - 1]!)?.style?.fill }"
            :style="style(row, column)"
            ><button
              v-if="!active && panels['./filter.vue'] && view.rows[row - 1] === view.heading"
              type="button"
              class="filter-heading"
              @pointerdown.stop.prevent
              :aria-label="'Filter ' + (text || columnName(view.columns[column - 1]!))"
              :title="'Filter ' + (text || columnName(view.columns[column - 1]!))"
              tabindex="-1"
              @click.stop="
                grid?.focus();
                grid?.select(row, column);
                view.panel = 'filter';
              "
            >
              <AppIcon name="chevron-down" :size="14" /></button
            ><template v-if="view.preview && view.mark?.(view.rows[row - 1]!, view.columns[column - 1]!)"
              ><del>{{ text }}</del> →
              <strong>{{ view.preview(view.rows[row - 1]!, view.columns[column - 1]!) || 'Empty' }}</strong></template
            ><template v-else>{{ text }}</template></span
          ></template
        >
      </WorkGrid>
      <p v-else class="hint">This sheet is empty.</p>
    </div>
    <FormatCells
      v-if="view.panel === 'format'"
      :look="look"
      :address="selected.address"
      :busy="busy || !!draft"
      :has-copy="!!copiedLook"
      @copy-look="copyLook"
      @paste-look="copiedLook && format(copiedLook)"
      @highlight="highlight"
      @apply="format"
      @close="view.panel = null"
    />
    <SummaryPanel
      v-if="view.panel === 'summary' || view.panel === 'chart'"
      :key="view.sheet.name"
      :scope="view.rows"
      :title="view.panel === 'summary' ? 'Summary' : 'Chart'"
      :headings="summaryLabels"
      :handle="view.file?.handle"
      :name="view.book.name"
      :initial="config"
      :run="summarize"
      :compute="
        view.file && /\.[ct]sv$/i.test(view.file.name) && !view.table && view.heading === 1 && view.rows.length <= 100001
          ? calculate
          : undefined
      "
      @change="config = $event"
      @detail="drill"
      @close="view.panel = null"
    />
    <ReadingOptions
      :key="view.sheet.name"
      v-if="view.panel === 'read'"
      :view="view"
      :notices="
        selected.noResult
          ? [
              'No result was saved for this formula. Open and save the workbook in a spreadsheet program to see its value.',
              ...notices,
            ]
          : notices
      "
      @read="emit('read', $event)"
    />
    <component v-for="(part, key) in panels" :is="part" :key="view.sheet.name + key" :view="view" />
  </div>
  <div class="bottom">
    <nav role="tablist" aria-label="Sheets" class="sheet-tabs scroll">
      <button
        v-for="(sheet, i) in view.book.sheets"
        :key="sheet.name"
        type="button"
        role="tab"
        :aria-selected="sheet.name === view.sheet.name"
        :tabindex="sheet.name === view.sheet.name ? 0 : -1"
        :aria-label="sheet.name + (sheet.hidden ? ', Hidden' : '')"
        @keydown="sheetKey($event, i)"
        @click="pickSheet(sheet.name)"
      >
        {{ sheet.name }}<span v-if="sheet.hidden">Hidden</span>
      </button>
    </nav>
    <footer class="status">
      <span>{{ count }}</span>
      <span v-if="stats.sum">Sum {{ stats.sum }}</span>
      <span v-if="stats.average">Average {{ stats.average }}</span>
      <span>Count {{ stats.count.toLocaleString() }}</span>
    </footer>
  </div>
  <ModalDialog v-if="recovered" title="Restore workbook edits?" @close="() => {}">
    <p>
      QuireHut kept a local copy of {{ recovered.length.toLocaleString() }} changed cells on {{ view.sheet.name }}. Your file has
      not changed.
    </p>
    <p v-if="recoveryError" role="alert">{{ recoveryError }}</p>
    <div class="row">
      <button class="btn primary" :disabled="busy" @click="restoreDraft">Restore edits</button
      ><button class="btn" :disabled="busy" @click="clearDraft">Discard recovery copy</button>
    </div>
  </ModalDialog>
  <ModalDialog v-if="dialog === 'discard'" title="Discard workbook changes?" @close="dialog = undefined">
    <p>These edits have not been saved. Your original file is unchanged.</p>
    <div class="row wrap">
      <button class="btn" @click="dialog = undefined">Keep editing</button
      ><button class="btn" @click="discard">Discard changes</button
      ><button class="btn primary" @click="save()">Save a copy</button>
    </div>
  </ModalDialog>
  <ModalDialog v-if="dialog === 'replace'" title="Replace this file?" @close="dialog = undefined">
    <p>
      This changes <strong>{{ view.file?.name }}</strong> on disk. QuireHut will first check the new workbook and keep a backup
      beside the original. The backup will appear in History.
    </p>
    <p>Choose the original file in the next window. Signed workbooks cannot be replaced.</p>
    <div class="row wrap">
      <button class="btn" @click="dialog = undefined">Cancel</button><button class="btn" @click="save()">Save a copy</button
      ><button class="btn danger" @click="save(true)">Replace this file</button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.edit-hint {
  padding: 5px 16px;
  color: var(--muted);
}
.edit-hint[role='alert'] {
  color: var(--danger);
}
.line .value:not([readonly]) {
  outline: 2px solid var(--action);
  border-radius: var(--r-s);
  background: var(--canvas);
}
.line,
.status,
.sheet-tabs {
  display: flex;
  align-items: center;
  gap: 12px;
  background: var(--panel);
  padding: 4px 16px;
  font-size: 13px;
  border-bottom: 1px solid var(--line);
  flex: none;
}
.address {
  color: var(--action);
  font-weight: 600;
  min-width: 52px;
  max-width: 28%;
}
.value {
  flex: 1;
  min-width: 0;
  font: inherit;
  line-height: 20px;
  resize: none;
  color: var(--ink);
  background: var(--panel);
  padding: 4px 8px;
  border: 0;
  border-left: 1px solid var(--line);
}
.line .btn {
  font-size: 13px;
  padding: 0 8px;
  min-height: 28px;
}
.messages {
  flex: none;
  max-height: 24%;
  font-size: 13px;
}
.check {
  padding: 8px 16px;
  background: var(--warn-tint);
  color: var(--warn);
}
.check p {
  margin-right: auto;
}
.check button {
  font-size: 13px;
  min-height: 28px;
}
.work {
  display: flex;
  min-height: 0;
  flex: 1;
}
.surface {
  flex: 1;
  min-width: 0;
  padding: 0;
}
.surface :deep([role='gridcell']) {
  padding: 0;
}
.entry {
  width: 100%;
  height: 100%;
  padding: 0 8px;
  align-content: center;
  white-space: pre;
  outline-offset: -4px;
  line-height: 1.55;
}
.surface :deep(.cell[aria-selected='true'] .entry.painted) {
  outline: 1px dashed currentColor;
  outline-offset: -3px;
}
.surface :deep(.cell[aria-selected='true'] .entry:not(.painted)),
:global([data-theme='contrast'] .spreadsheet .entry) {
  color: inherit !important;
  background-color: transparent !important;
}
.sheet-tabs {
  gap: 4px;
  border-top: 1px solid var(--line);
}
.sheet-tabs button {
  font-weight: 600;
  white-space: nowrap;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 12px;
  border-radius: var(--r-s);
  color: var(--muted);
}
.sheet-tabs button:hover {
  background: var(--canvas);
}
.sheet-tabs button[aria-selected='true'] {
  color: var(--tint-ink);
  background: var(--tint);
  box-shadow: inset 0 2px var(--action);
  border-radius: 0;
}
.sheet-tabs span {
  font-size: 12px;
  font-weight: 400;
}
.status {
  color: var(--muted);
  gap: 16px;
  background: var(--canvas);
  font-variant-numeric: tabular-nums;
  flex-wrap: wrap;
}
.status .row {
  margin-left: auto;
}
.applied {
  padding: 4px 16px;
}
.filter-heading {
  float: right;
  color: inherit;
  height: 100%;
}
.bottom {
  display: flex;
  align-items: center;
  border-top: 1px solid var(--line);
  background: var(--panel);
  overflow-x: auto;
  min-height: 36px;
}
.sheet-tabs {
  padding-block: 0;
  border: 0;
  flex: 1;
  min-width: 100px;
}
.status {
  background: var(--panel);
  border: 0;
  white-space: nowrap;
  gap: 12px;
}
.status span + span {
  border-left: 1px solid var(--line);
  padding-left: 12px;
}
</style>
