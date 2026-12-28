<script setup lang="ts">
import { computed, ref, watch, type CSSProperties } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import LinkedTable from '@/notes/links/LinkedTable.vue';
import { linkOf, lookCss, mergeLook, tableBlock, type Grid } from './layout';
import type { Block, BorderLook, Look, TableLook } from './review';
const props = defineProps<{
  grid: Grid;
  locked: boolean;
  disabled: boolean;
  /** Whether a person works in this table. Its tools show only then. */
  active?: boolean;
  name: string;
  tableLook?: TableLook;
  normal?: Look;
}>();
const emit = defineEmits<{ change: [block: Block, typed?: { place: string; before: string; after: string }]; select: [] }>();
const place = computed(() => linkOf(props.grid));
const column = ref(0),
  row = ref(0),
  removing = ref<'row' | 'column'>();
const columns = computed(() => props.grid.rows[0]!.length);
function borderRule(edge?: BorderLook): string | undefined {
  if (!edge) return undefined;
  const color = /^[0-9a-fA-F]{6}$/.test(edge.color) ? '#' + edge.color : '#000000';
  const style = ['solid', 'dotted', 'dashed', 'double'].includes(edge.style) ? edge.style : 'solid';
  return `${edge.widthPt}pt ${style} ${color}`;
}
function cellStyle(i: number, j: number): CSSProperties {
  const cell = props.tableLook?.cells?.[i]?.[j];
  const css: CSSProperties = cell?.text ? lookCss(mergeLook(props.normal, cell.text), 'inline') : {};
  if (cell?.shading && /^[0-9a-fA-F]{6}$/.test(cell.shading)) css.backgroundColor = '#' + cell.shading;
  if (cell?.borderTop) css.borderTop = borderRule(cell.borderTop);
  if (cell?.borderRight) css.borderRight = borderRule(cell.borderRight);
  if (cell?.borderBottom) css.borderBottom = borderRule(cell.borderBottom);
  if (cell?.borderLeft) css.borderLeft = borderRule(cell.borderLeft);
  if (cell?.paddingPt) css.padding = cell.paddingPt.map((v) => v + 'pt').join(' ');
  if (cell?.valign) css.verticalAlign = cell.valign as CSSProperties['verticalAlign'];
  return css;
}
function colWidth(j: number): string | undefined {
  const w = props.grid.widths?.[j] ?? props.tableLook?.widths?.[j];
  return w ? w + '%' : undefined;
}
const merged = computed(() => props.grid.spans?.some((r) => r.some((v) => v !== 1)));
const activeSpan = computed(() => props.grid.spans?.[row.value]?.[column.value] ?? 1);
watch(
  () => props.grid,
  () => {
    row.value = Math.max(0, Math.min(row.value, props.grid.rows.length - 1));
    column.value = Math.max(0, Math.min(column.value, columns.value - 1));
    if (!activeSpan.value) column.value = 0;
  },
);
function patch(fn: (g: Grid) => void) {
  if (props.locked || props.disabled) return;
  const grid = {
    ...props.grid,
    rows: props.grid.rows.map((r) => [...r]),
    spans: props.grid.spans?.length ? props.grid.spans.map((r) => [...r]) : undefined,
  };
  fn(grid);
  emit('change', tableBlock(grid));
}

function select(i: number, j: number) {
  row.value = i;
  column.value = j;
  emit('select');
}
function cell(i: number, j: number, e: Event) {
  if (props.locked || props.disabled) return;
  const before = props.grid.rows[i]![j]!,
    after = (e.target as HTMLTextAreaElement).value;
  const rows = props.grid.rows.map((r) => [...r]);
  rows[i]![j] = after;
  emit('change', tableBlock({ ...props.grid, rows }), { place: i + ':' + j, before, after });
}
function merge() {
  patch((g) => {
    const i = row.value,
      j = column.value;
    const spans = (g.spans ??= g.rows.map((r) => r.map(() => 1)));
    if (activeSpan.value > 1) {
      for (let k = j; k < j + activeSpan.value; k++) spans[i]![k] = 1;
    } else {
      const next = spans[i]![j + 1]!;
      spans[i]![j] = 1 + next;
      spans[i]![j + 1] = 0;
      const values = g.rows[i]!;
      values[j] = [values[j], values[j + 1]].filter(Boolean).join('\n');
      values[j + 1] = '';
    }
  });
}
function remove() {
  patch((g) => {
    if (removing.value === 'row') {
      g.rows.splice(row.value, 1);
      g.spans?.splice(row.value, 1);
    } else {
      for (const r of g.rows) r.splice(column.value, 1);
      delete g.spans;
      delete g.widths;
    }
  });
  removing.value = undefined;
}
function width(e: Event) {
  const percent = Number((e.target as HTMLInputElement).value);
  if (!Number.isInteger(percent) || percent < 5 || percent > 100 - 5 * (columns.value - 1)) return;
  patch((g) => {
    const other = Math.floor((100 - percent) / (columns.value - 1));
    g.widths = g.rows[0]!.map((_, i) => (i === column.value ? percent : other));
    const last = column.value === columns.value - 1 ? 0 : columns.value - 1;
    g.widths[last]! += 100 - g.widths.reduce((sum, n) => sum + n, 0);
  });
}
</script>
<template>
  <div class="data" tabindex="-1" @focusin="emit('select')">
    <template v-if="place">
      <LinkedTable
        :place="place"
        :save="async () => !disabled"
        @apply="(next) => emit('change', tableBlock({ ...grid, rows: next.table! }, next))"
      />
      <p class="muted">Refresh works in this tab. The saved document keeps the displayed values.</p>
      <button class="btn quiet" :disabled="disabled" @click="patch(() => {})">Detach and edit</button>
    </template>
    <template v-else>
      <div class="table-wrap scroll">
        <table :class="{ 'styled-table': !!tableLook }" :aria-label="name" :style="{ minWidth: columns * 80 + 'px' }">
          <colgroup>
            <col v-for="(_, j) in grid.rows[0]" :key="j" :style="{ width: colWidth(j) }" />
          </colgroup>
          <tbody>
            <tr v-for="(r, i) in grid.rows" :key="i">
              <template v-for="(value, j) in r" :key="j">
                <component
                  v-if="grid.spans?.[i]?.[j] !== 0"
                  :is="grid.header && !i ? 'th' : 'td'"
                  :colspan="grid.spans?.[i]?.[j] ?? 1"
                  :style="cellStyle(i, j)"
                  :class="{ active: !locked && row === i && column === j }"
                >
                  <span v-if="locked">{{ value }}</span>
                  <textarea
                    v-else
                    :aria-label="'Row ' + (i + 1) + ', column ' + (j + 1)"
                    :value="value"
                    :disabled="disabled"
                    rows="1"
                    @focus="select(i, j)"
                    @input="cell(i, j, $event)"
                  />
                </component>
              </template>
            </tr>
          </tbody>
        </table>
      </div>
      <small v-if="locked && active">Original table · Kept as it is</small>
      <small v-else-if="grid.original && active">Edit cell text here. The original table layout stays in the copy.</small>
      <details v-else-if="!locked && !grid.original && active">
        <summary>Table options · Row {{ row + 1 }}, column {{ column + 1 }}</summary>
        <fieldset :disabled="disabled">
          <label
            ><input type="checkbox" :checked="grid.header" @change="patch((g) => (g.header = !g.header))" /> Heading row</label
          >
          <label v-if="columns > 1"
            >Column width
            <input
              type="number"
              min="5"
              :max="100 - 5 * (columns - 1)"
              :value="grid.widths?.[column] ?? Math.floor(100 / columns)"
              @change="width"
            />%</label
          >
          <button
            class="btn"
            :disabled="grid.rows.length >= 100 || (grid.rows.length + 1) * columns > 1000"
            @click="
              patch((g) => {
                g.rows.push(Array(columns).fill(''));
                g.spans?.push(Array(columns).fill(1));
              })
            "
          >
            Add row
          </button>
          <button
            class="btn"
            :disabled="columns >= 16 || grid.rows.length * (columns + 1) > 1000"
            @click="
              patch((g) => {
                g.rows.forEach((r) => r.push(''));
                g.spans?.forEach((r) => r.push(1));
                delete g.widths;
              })
            "
          >
            Add column
          </button>
          <button class="btn" :disabled="activeSpan === 1 && column === columns - 1" @click="merge">
            {{ activeSpan > 1 ? 'Split cell' : 'Merge right' }}
          </button>
          <button class="btn" :disabled="grid.rows.length < 2" @click="removing = 'row'">Delete row</button>
          <button class="btn" :disabled="columns < 2 || merged" @click="removing = 'column'">Delete column</button>
        </fieldset>
      </details>
      <ModalDialog
        v-if="removing"
        :title="'Delete ' + removing + ' ' + ((removing === 'row' ? row : column) + 1) + '?'"
        @close="removing = undefined"
      >
        <p>These cells will be removed. You can undo this change.</p>
        <p>{{ (removing === 'row' ? grid.rows[row]! : grid.rows.map((r) => r[column])).join(' · ').slice(0, 300) }}</p>
        <div class="row">
          <button class="btn" @click="removing = undefined">Cancel</button
          ><button class="btn danger" @click="remove">Delete</button>
        </div>
      </ModalDialog>
    </template>
  </div>
</template>
<style scoped>
.data {
  font: inherit;
  max-width: 100%;
  margin-block: 10pt;
}
.table-wrap {
  overflow: auto;
  max-height: 62vh;
}
table {
  width: 100%;
  table-layout: fixed;
  border-collapse: collapse;
}
th,
td {
  border: 0.5pt solid #bfcbd6;
  text-align: left;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
  min-width: 60px;
  padding: 3pt 5.4pt;
  vertical-align: top;
}
table:not(.styled-table) th {
  background: #e8efff;
  font-weight: bold;
}
textarea {
  display: block;
  field-sizing: content;
  resize: none;
  min-height: 1.55em;
  max-height: 8em;
  font: inherit;
  width: 100%;
  min-width: 58px;
  background: transparent;
  color: inherit;
  padding: 1px;
  border: 0;
}
.active:focus-within {
  box-shadow: inset 0 0 0 2px #0563c1;
}
details {
  font-size: 12px;
  margin: 6px 0;
}
summary {
  cursor: pointer;
  color: #0563c1;
}
fieldset {
  padding: 10px 0;
  border: none;
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  align-items: center;
}
input[type='number'] {
  width: 5em;
}
small {
  font-size: 12px;
  color: #4a5568;
}
</style>
