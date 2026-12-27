<script setup lang="ts">
import { computed, shallowRef, watchEffect, type Component } from 'vue';
import AddToNote from '@/notes/links/AddToNote.vue';
import WorkGrid from '@/components/grid/WorkGrid.vue';
import { columnName } from '@/components/grid/grid';
import AppIcon from '@/components/AppIcon.vue';
import WorkspaceBar from '@/components/work/WorkspaceBar.vue';
import NoticeLine from '@/components/work/NoticeLine.vue';
import ReadingOptions from './ReadingOptions.vue';
import { address, totals, type SheetView, type Panel } from './view';
import type { DataImportOptions } from '@/lib/data';

const props = defineProps<{ view: SheetView }>();
const emit = defineEmits<{ sheet: [name: string]; read: [options: DataImportOptions]; compare: [] }>();
const grid = shallowRef<InstanceType<typeof WorkGrid>>();
watchEffect(() => {
  props.view.grid = grid.value ?? null;
});
const panels = import.meta.glob<Component>('./{find,filter,clean,range,save}.vue', { eager: true, import: 'default' });
const actions = (['find', 'filter', 'clean', 'range'] as const)
  .filter((name) => panels['./' + name + '.vue'])
  .map((name) => ({
    label: name === 'range' ? 'Compare' : name[0]!.toUpperCase() + name.slice(1),
    run: () => toggle(name),
  }));
function toggle(panel: Panel) {
  props.view.panel = props.view.panel === panel ? null : panel;
}
const primary = panels['./save.vue']
  ? { label: 'Save a copy', run: () => toggle('save') }
  : { label: 'Compare two files', run: () => emit('compare') };
const notices = computed(() => [...new Set([...props.view.sheet.notices, ...props.view.book.notices])]);
const stats = computed(() => totals(props.view));
const count = computed(() => {
  const { rows, allRows, heading } = props.view;
  const amount = (list: number[]) => {
    const first = list.findIndex((r) => r > heading);
    return first === -1 ? 0 : list.length - first;
  };
  const total = amount(allRows);
  return (
    (rows === allRows ? '' : amount(rows).toLocaleString() + ' of ') + total.toLocaleString() + (total === 1 ? ' row' : ' rows')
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
  const look = view.sheet.looks[data?.look ?? -1];
  const colour = (s?: string | null) => (s && /^#[a-f0-9]{6}$/i.test(s) ? s : undefined);
  return {
    fontWeight: look?.bold || row === view.heading ? 600 : undefined,
    fontStyle: look?.italic ? 'italic' : undefined,
    fontFamily: look?.font && /^[\p{L}\p{N} -]{1,80}$/u.test(look.font) ? look.font : undefined,
    fontSize: look ? Math.max(12, Math.min(20, Math.round((look.size * view.zoom) / 100))) + 'px' : undefined,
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
  emit('sheet', tabs[next]!.name);
}
</script>
<template>
  <WorkspaceBar :name="view.book.name" state="Read only" :actions="actions" :primary="primary" />
  <div class="line">
    <output class="address clip" :title="selected.address">{{ selected.address }}</output>
    <textarea aria-label="Value or formula" class="value" :rows="selected.lines" :value="selected.value" wrap="off" readonly />
    <AddToNote
      v-if="view.file && !view.table && view.rows.length && view.columns.length"
      :file="view.file"
      :sheet="view.sheet.name"
      :cells="selected.address"
      :sample="sample"
    />
    <span v-if="selected.merged" class="hint">Merged {{ selected.merged }}</span>
    <button
      type="button"
      class="btn quiet"
      aria-label="How was this read?"
      :aria-expanded="view.panel === 'read'"
      @click="toggle('read')"
    >
      <AppIcon name="info" :size="16" /> How was this read?
    </button>
  </div>
  <div class="messages scroll">
    <div v-if="view.filter || view.sort" class="row wrap applied">
      <template v-if="view.filter"
        ><span class="clip grow">{{ view.filter.label }}</span
        ><button type="button" class="btn quiet" @click="view.filter.clear">Clear</button></template
      >
      <template v-if="view.sort"
        ><span class="clip grow">{{ view.sort.label }}</span
        ><button type="button" class="btn quiet" @click="view.sort.clear">Original order</button></template
      >
    </div>
    <div v-if="!view.confirmed && !view.table" class="row wrap check">
      <p>Row {{ view.heading }} looks like the heading.</p>
      <button class="btn" type="button" @click="view.confirmed = true">Use row {{ view.heading }}</button>
      <button class="btn quiet" type="button" @click="view.panel = 'read'">Choose another</button>
    </div>
    <NoticeLine
      v-if="selected.noResult"
      tone="check"
      message="This formula has no saved result."
      :action="{ label: 'Details', run: () => (view.panel = 'read') }"
    />
    <NoticeLine
      v-else-if="notices.length && view.panel !== 'read'"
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
        :menu="view.menu"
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
          ><span class="entry clip" :style="style(row, column)"
            ><button
              v-if="panels['./filter.vue'] && view.rows[row - 1] === view.heading"
              type="button"
              class="filter-heading"
              @pointerdown.stop.prevent
              :aria-label="'Filter ' + (text || columnName(view.columns[column - 1]!))"
              tabindex="-1"
              @click.stop="
                grid?.focus();
                grid?.select(row, column);
                view.panel = 'filter';
              "
            >
              <AppIcon name="chevron-down" :size="14" /></button
            >{{ text }}</span
          ></template
        >
      </WorkGrid>
      <p v-else class="hint">This sheet is empty.</p>
    </div>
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
      @click="sheet.name !== view.sheet.name && emit('sheet', sheet.name)"
    >
      {{ sheet.name }}<span v-if="sheet.hidden">Hidden</span>
    </button>
  </nav>
  <footer class="status">
    <span>{{ count }}</span>
    <span v-if="stats.sum">Sum {{ stats.sum }}</span>
    <span v-if="stats.average">Average {{ stats.average }}</span>
    <span>Count {{ stats.count.toLocaleString() }}</span>
    <div class="row">
      <button type="button" class="icon-btn" aria-label="Zoom out" :disabled="view.zoom <= 70" @click="view.zoom -= 10">
        <AppIcon name="minus" :size="16" />
      </button>
      <span>{{ view.zoom }}%</span>
      <button type="button" class="icon-btn" aria-label="Zoom in" :disabled="view.zoom >= 200" @click="view.zoom += 10">
        <AppIcon name="plus" :size="16" />
      </button>
    </div>
  </footer>
</template>
<style scoped>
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
  padding: 8px 12px;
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
.surface :deep(.cell[aria-selected='true'] .entry),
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
  box-shadow: inset 0 -2px var(--action);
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
</style>
