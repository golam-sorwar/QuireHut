<script setup lang="ts">
import { computed, nextTick, ref, shallowRef, watchEffect, watch, type Component } from 'vue';
import SendTo from '@/components/work/SendTo.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import HighlightCells from './HighlightCells.vue';
import SheetToolbar from './SheetToolbar.vue';
import TickBox from './TickBox.vue';
import GridTools from './GridTools.vue';
import { gridMenu, sheetMenus, styleOf, useGridTools, type Handler, type Handlers } from './commands';
import type { StyleOf } from './borders';
import { drawn } from './highlight';
import { useEditing } from './useEditing';
import WorkGrid from '@/components/grid/WorkGrid.vue';
import { columnName } from '@/components/grid/grid';
import AppIcon from '@/components/AppIcon.vue';
import StatusBar from '@/components/work/StatusBar.vue';
import StudioHeader from '@/components/work/StudioHeader.vue';
import SummaryPanel from './SummaryPanel.vue';
import { project, type Config, type Detail } from './summary';
import { headings, workbookNotices } from './save';
import { readFailure } from './read';
import { columnsAfter } from './room';
import { savedRows, savedScope } from './savedScope';
import NoticeLine from '@/components/work/NoticeLine.vue';
import ReadingOptions from './ReadingOptions.vue';
import { address, columnOf, placeOf, rowOf, totals, usedRows, type SheetView, type Panel } from './view';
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
  notice.value = 'Formatting copied. Select the destination cells, then choose Paste formatting.';
  warning.value = '';
}
const { tool, tools, goKey } = useGridTools();
function gridKey(e: KeyboardEvent) {
  if (goKey(e, commands.value)) return;
  const style = styleOf(e);
  if (!style || !formatting.value || formatting.value.disabled) return key(e);
  e.preventDefault();
  e.stopPropagation();
  void format({ [style]: !look.value[style] });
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
  if (modified.value && panel !== 'highlight') {
    warning.value = 'Save a workbook copy and finish editing to use this tool.';
    return;
  }
  if (panel === 'highlight') {
    if (!active.value) enter();
  } else active.value = false;
  props.view.panel = props.view.panel === panel ? null : panel;
}
function currentCoords() {
  const v = props.view;
  const { firstRow, firstColumn, lastRow, lastColumn } = v.selection;
  return {
    r: rowOf(v, firstRow) ?? 1,
    c: columnOf(v, firstColumn) ?? 1,
    lastR: rowOf(v, lastRow) ?? rowOf(v, firstRow) ?? 1,
    lastC: columnOf(v, lastColumn) ?? columnOf(v, firstColumn) ?? 1,
    viewRow: firstRow,
    viewCol: firstColumn,
  };
}
/** Empty rows and columns after the data, for a sheet that can be typed in. */
const room = computed(() => {
  const { rows, columns } = props.view.room;
  return enabled.value ? { rows: rows.length, columns: columns.length } : { rows: 0, columns: 0 };
});
async function reach(row: number, column: number) {
  const { asked } = props.view;
  props.view.asked = { rows: Math.max(asked.rows, row), columns: Math.max(asked.columns, column) };
  await nextTick();
}
const canLayout = computed(() => enabled.value && !props.view.order && !busy.value && !draft.value);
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
const formatting = computed(() =>
  enabled.value
    ? {
        look: look.value,
        text: cell(props.view.selection.firstRow, props.view.selection.firstColumn),
        disabled: busy.value || !!draft.value,
        apply: (style: StyleOf) => void format(style),
        insert: (name: string) => begin('=' + name + '('),
      }
    : undefined,
);
const commands = computed<Handlers>(() => {
  const { r, c, lastR, lastC, viewRow, viewCol } = currentCoords();
  const still = busy.value || !!draft.value;
  const step = (change: Parameters<typeof layout>[0], possible = true): Handler => ({
    run: () => void layout(change),
    disabled: !canLayout.value || !possible,
  });
  const open = (panel: Panel): Handler => ({ run: () => toggle(panel), on: props.view.panel === panel });
  const area = { firstRow: r, lastRow: lastR, firstColumn: c, lastColumn: lastC };
  return {
    ...tools(still || !grid.value, enabled.value),
    ...(props.view.sort && !active.value ? { clearSort: { run: props.view.sort.clear, disabled: still } } : {}),
    save: { run: openSave, disabled: busy.value },
    ...(canReplace.value ? { replace: { run: () => (dialog.value = 'replace') } } : {}),
    find: open('find'),
    reading: open('read'),
    filter: open('filter'),
    clean: open('clean'),
    compare: open('range'),
    ...(props.view.columns.length ? { summary: open('summary'), chart: open('chart') } : {}),
    ...(before.value ? { back: { run: restore, disabled: still } } : {}),
    ...(enabled.value
      ? {
          undo: { run: () => undo(), disabled: still || !editor.value.canUndo },
          redo: { run: () => undo(true), disabled: still || !editor.value.canRedo },
          edit: { run: () => begin(), disabled: still },
          fill: { run: () => void fill(), disabled: still },
          series: { run: () => void fill(true), disabled: still },
          clear: { run: () => void clear(), disabled: still },
          highlight: { ...open('highlight'), disabled: still },
          copyLook: { run: copyLook, disabled: still },
          pasteLook: { run: () => copiedLook.value && void format(copiedLook.value), disabled: still || !copiedLook.value },
        }
      : {}),
    ...(enabled.value && !props.view.order
      ? {
          rowAbove: step({ op: 'insertRow', at: r }),
          deleteRow: step({ op: 'deleteRow', at: r }),
          columnLeft: step({ op: 'insertColumn', at: c }),
          deleteColumn: step({ op: 'deleteColumn', at: c }),
          rowEnd: { run: () => void extend(true), disabled: still },
          columnEnd: { run: () => void extend(false), disabled: still },
          hideRow: step({ op: 'hideRow', at: r }),
          unhideRows: step({ op: 'unhideRow' }),
          hideColumn: step({ op: 'hideColumn', at: c }),
          unhideColumns: step({ op: 'unhideColumn' }),
          freezeHere: step({ op: 'freeze', rows: Math.max(0, viewRow - 1), columns: Math.max(0, viewCol - 1) }),
          unfreeze: step({ op: 'unfreeze' }),
          merge: step({ op: 'merge', ...area }, r !== lastR || c !== lastC),
          unmerge: step({ op: 'unmerge', ...area }, !!props.view.sheet.merged.length),
        }
      : {}),
  };
});
const menus = computed(() =>
  sheetMenus(commands.value, formatting.value, { at: props.view.zoom, set: (n) => (props.view.zoom = n) }),
);
const contextMenu = computed(() => {
  return [
    ...(active.value ? [] : props.view.menu),
    ...gridMenu(commands.value, [
      ['rowAbove', 'deleteRow', 'hideRow', 'unhideRows'],
      ['columnLeft', 'deleteColumn', 'hideColumn', 'unhideColumns'],
      ['freezeHere', 'unfreeze', 'merge', 'unmerge'],
    ]),
  ];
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
  if (!before.value || busy.value || draft.value) return;
  props.view.order = before.value.order;
  before.value = undefined;
  props.view.panel = 'summary';
}
const notices = computed(() => workbookNotices(props.view.book.notices, props.view.sheet.notices));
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
  const r = rowOf(view, firstRow) ?? 1,
    c = columnOf(view, firstColumn) ?? 1;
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
  return view.text(rowOf(view, r)!, columnOf(view, c)!);
}
const records = computed(() => savedRows(props.view));
const scope = computed(() => {
  const { rows, selection, sheet, heading, customReading } = props.view;
  return {
    ...savedScope(records.value, selection),
    hiddenColumns: sheet.hiddenColumns.length,
    dirty: modified.value || !!busy.value,
    blocked:
      heading !== 1 || rows[0] !== 1 || customReading ? 'Save a copy with headings in row 1 and open it first.' : undefined,
  };
});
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
/** A yes or no that the file shows as a tick box. */
function boxed(r: number, c: number) {
  const view = props.view;
  const data = view.cell(rowOf(view, r)!, columnOf(view, c)!);
  return data?.kind === 'boolean' && !!view.sheet.looks[data.look]?.tick;
}
function style(r: number, c: number) {
  const view = props.view;
  const row = rowOf(view, r)!,
    col = columnOf(view, c)!;
  const data = view.cell(row, col);
  const look = {
    ...drawn(view.sheet.looks[data?.look ?? -1], editor.value.lookup(row, col)?.style),
    ...editor.value.colourStyle(row, col),
  };
  const colour = (s?: string | null) => (s && /^#[a-f0-9]{6}$/i.test(s) ? s : undefined);
  return {
    fontWeight: (editor.value.lookup(row, col)?.style?.bold ?? (look?.bold || row === view.heading)) ? 600 : 400,
    textDecorationLine: look.line,
    alignContent: look.place,
    whiteSpace: look.wrap ? 'pre-wrap' : undefined,
    overflowWrap: look.wrap ? 'anywhere' : undefined,
    ...look.images,
    fontStyle: look?.italic ? 'italic' : undefined,
    fontFamily: look?.font && /^[\p{L}\p{N} -]{1,80}$/u.test(look.font) ? look.font : undefined,
    fontSize: look.pixels ? Math.max(8, Math.min(128, Math.round((look.pixels * view.zoom) / 100))) + 'px' : undefined,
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
      <SheetToolbar :commands="commands" :formatting="formatting" />
    </template>
  </StudioHeader>
  <GridTools
    v-if="tool"
    :tool="tool"
    :commands="commands"
    :grid="grid"
    :selection="view.selection"
    :address="selected.address"
    :labels="[...view.columns, ...(room.columns && view.after ? columnsAfter(view.after) : [])].map(columnName)"
    :position="(source) => (room.rows ? placeOf(view, source) : view.rows.indexOf(source) + 1)"
    :reach="reach"
    @close="tool = undefined"
  />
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
    <SendTo
      note-shortcut
      :sample="sample"
      v-if="view.file && !view.table && !draft && view.rows.length && view.columns.length"
      :file="view.file"
      :sheet="view.sheet.name"
      :cells="selected.address"
      :rows="selectionRows"
      :scope="scope"
      :reading="
        view.sheet.delimiter ? { delimiter: view.sheet.delimiter, encoding: view.sheet.encoding.toLowerCase() } : undefined
      "
      :can-link-table="!scope.dirty && !view.sort && !view.filter && !view.order"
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
    <p class="edit-hint" v-if="notices.warning" role="status">
      <strong>{{ modified && excel ? notices.kept : notices.found }}</strong> {{ notices.warning }}
    </p>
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
      v-else-if="!active && notices.other.length && view.panel !== 'read'"
      tone="check"
      :message="notices.other[0]!"
      :action="{ label: 'Details', run: () => (view.panel = 'read') }"
    />
  </div>
  <div class="work">
    <div class="surface">
      <WorkGrid
        v-if="(view.rows.length && view.columns.length) || (room.rows && room.columns)"
        ref="grid"
        :key="view.sheet.name"
        :label="view.sheet.name"
        :rows="view.rows.length"
        :columns="view.columns.length"
        :room-rows="room.rows"
        :room-columns="room.columns"
        :row-label="(r) => String(rowOf(view, r))"
        :column-label="(c) => columnName(columnOf(view, c)!)"
        :cell="cell"
        :widths="view.widths"
        :zoom="view.zoom"
        :frozen-rows="view.sheet.frozenRows"
        :frozen-columns="view.sheet.frozenColumns"
        :menu="contextMenu"
        :inert="!!draft || busy"
        :editable="active"
        @keydown="gridKey"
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
            ><TickBox v-else-if="boxed(row, column)" :on="text === 'TRUE'" still /><template v-else>{{ text }}</template></span
          ></template
        >
      </WorkGrid>
      <p v-else class="hint">This sheet is empty.</p>
    </div>
    <HighlightCells
      v-if="view.panel === 'highlight'"
      :address="selected.address"
      :busy="busy || !!draft"
      @highlight="highlight"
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
      :apply-import="enabled && !busy && !modified && !recovered ? editor.restore : undefined"
      @applied="enter"
      :notices="
        selected.noResult
          ? [
              'No result was saved for this formula. Open and save the workbook in a spreadsheet program to see its value.',
              ...notices.all,
            ]
          : notices.all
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
    <StatusBar v-model:zoom="view.zoom">
      <span>{{ count }}</span>
      <template #right>
        <span v-if="stats.sum">Sum {{ stats.sum }}</span>
        <span v-if="stats.average">Average {{ stats.average }}</span>
        <span class="count">Count {{ stats.count.toLocaleString() }}</span>
      </template>
    </StatusBar>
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
    <p v-if="notices.kept && excel">{{ notices.kept }}</p>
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
    <p v-if="notices.kept">{{ notices.kept }}</p>
    <div class="row wrap">
      <button class="btn" @click="dialog = undefined">Cancel</button><button class="btn" @click="save()">Save a copy</button
      ><button class="btn danger" @click="save(true)">Replace this file</button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.edit-hint {
  padding: 4px 16px;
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
  color: var(--accent);
  background: var(--light);
  box-shadow: inset 0 2px var(--accent);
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
  position: absolute;
  inset: 0 0 0 auto;
  display: grid;
  place-items: center;
  width: 24px;
  color: inherit;
}
.entry:has(.filter-heading) {
  position: relative;
  padding-right: 24px;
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
.count {
  white-space: nowrap;
}
</style>
