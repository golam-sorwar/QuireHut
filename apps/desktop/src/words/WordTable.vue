<script setup lang="ts">
import { computed, ref, watch, type CSSProperties } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import LinkedTable from '@/notes/links/LinkedTable.vue';
import { linkOf, lookCss, mergeLook, spreadsheetCopy, tableBlock, tableRows, type Grid, type TableDesign } from './layout';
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
  /** Room before rows that begin on a new page, in pixels. */
  rooms?: Record<number, number> | undefined;
}>();
const emit = defineEmits<{ change: [block: Block, typed?: { place: string; before: string; after: string }]; select: [] }>();
const place = computed(() => linkOf(props.grid));
const copied = computed(() => spreadsheetCopy(props.grid));
const column = ref(0),
  row = ref(0),
  removing = ref<'row' | 'column'>();
const columns = computed(() => props.grid.rows[0]!.length);
// The file's resolved cells describe the old layout, not edits made after reopening a table.
const imported = computed(() => (props.locked || props.grid.original ? props.tableLook : undefined));
const design = computed<TableDesign>(() => props.grid.design ?? {});
const tableStyle = computed<CSSProperties>(() => ({
  width: design.value.width ? design.value.width + '%' : undefined,
  marginLeft: design.value.position ? 'auto' : undefined,
  marginRight: design.value.position === 'center' ? 'auto' : undefined,
}));
function borderRule(edge?: BorderLook): string | undefined {
  if (!edge) return undefined;
  const color = /^[0-9a-fA-F]{6}$/.test(edge.color) ? '#' + edge.color : '#000000';
  const style = ['solid', 'dotted', 'dashed', 'double'].includes(edge.style) ? edge.style : 'solid';
  return `${edge.widthPt}pt ${style} ${color}`;
}
/** Lines are drawn with whole dots, and thicker than they are in the file. A row takes that back, or a long table would
 * end pages too early. */
function thicker(edge?: BorderLook): string {
  const wanted = ((edge?.widthPt ?? 0.5) * 96) / 72,
    dots = globalThis.devicePixelRatio || 1;
  return wanted ? `${wanted - Math.max(1, Math.floor(wanted * dots + 0.001)) / dots}px` : '0px';
}
function cellStyle(i: number, j: number): CSSProperties {
  const cell = imported.value?.cells?.[i]?.[j];
  // A new table has lines of the simplest height, as it is written.
  const css: CSSProperties = lookCss(mergeLook(props.normal, cell?.text ?? { lineHeight: '1' }), 'inline');
  (css as Record<string, string>)['--thicker'] = thicker(cell ? (cell.borderBottom ?? cell.borderTop) : undefined);
  if (!imported.value) {
    const { heading, striped, borders, padding, vertical, columns } = design.value;
    if (i === 0 && props.grid.header) {
      css.fontWeight = 'bold';
      css.backgroundColor = heading ? '#' + heading : '#e8efff';
      if (heading) css.color = '#ffffff';
    } else if (striped && i % 2 === 1) css.backgroundColor = '#f1f5f9';
    if (borders === 'rows') css.borderInline = 'none';
    if (borders === 'none') {
      css.border = 'none';
      css['--thicker'] = '0px';
    }
    if (padding != null) css.padding = padding + 'pt';
    if (vertical) css.verticalAlign = vertical === 'center' ? 'middle' : 'bottom';
    if (columns?.[j]) css.textAlign = columns[j];
    return css;
  }
  if (cell?.shading && /^[0-9a-fA-F]{6}$/.test(cell.shading)) css.backgroundColor = '#' + cell.shading;
  if (cell?.borderTop) css.borderTop = borderRule(cell.borderTop);
  if (cell?.borderRight) css.borderRight = borderRule(cell.borderRight);
  if (cell?.borderBottom) css.borderBottom = borderRule(cell.borderBottom);
  if (cell?.borderLeft) css.borderLeft = borderRule(cell.borderLeft);
  if (cell?.paddingPt) {
    // A cell holds one text here, so the room of its paragraphs is room in the cell.
    const [top, right, bottom, left] = cell.paddingPt,
      { spaceBeforePt: before = 0, spaceAfterPt: after = 0 } = cell.text ?? {};
    css.padding = [top + before, right, bottom + after, left].map((v) => v + 'pt').join(' ');
  }
  if (cell?.valign) css.verticalAlign = cell.valign as CSSProperties['verticalAlign'];
  return css;
}
function colWidth(j: number): string | undefined {
  const w = imported.value?.widths?.[j] ?? props.grid.widths?.[j];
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
  if (props.locked || props.disabled || props.grid.original) return;
  const grid = {
    ...props.grid,
    rows: props.grid.rows.map((r) => [...r]),
    spans: props.grid.spans?.length ? props.grid.spans.map((r) => [...r]) : undefined,
    design: props.grid.design && { ...props.grid.design, columns: props.grid.design.columns?.slice() },
  };
  fn(grid);
  if (grid.design) {
    if (!grid.header) delete grid.design.heading;
    if (grid.rows.length === 1) delete grid.design.striped;
  }
  emit('change', tableBlock(grid, place.value || copied.value ? 'copy' : undefined));
}

function option(key: keyof TableDesign, event: Event) {
  const input = event.target as HTMLInputElement;
  if (!input.validity.valid) {
    input.reportValidity();
    input.value = String(design.value[key] ?? '');
    return;
  }
  patch((g) => {
    const d: TableDesign = (g.design ??= {});
    if (key === 'columns') {
      const align = input.value;
      if (!d.columns?.length) d.columns = g.rows[0]!.map(() => '');
      d.columns[column.value] = align === 'center' || align === 'right' ? align : '';
    } else if (key === 'striped' || key === 'keepRows') d[key] = input.checked;
    else if (key === 'width' || key === 'padding') d[key] = input.value ? input.valueAsNumber : undefined;
    else Object.assign(d, { [key]: input.value });
  });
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
  emit('change', tableBlock({ ...props.grid, rows }, copied.value ? 'copy' : undefined), { place: i + ':' + j, before, after });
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
      g.design?.columns?.splice(column.value, 1);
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
        :disabled="disabled || locked"
        :prepare="tableRows"
        :save="async () => !disabled && !locked"
        @apply="(next) => emit('change', tableBlock({ ...grid, rows: next.table! }, next))"
      />
      <p class="muted">
        The Word file keeps only the values. With recent files on, QuireHut remembers the link on this computer.
      </p>
      <button class="btn quiet" :disabled="disabled || locked" @click="patch(() => {})">Detach and edit</button>
    </template>
    <template v-else>
      <div>
        <table :style="tableStyle" :aria-label="copied ? name + ' · Spreadsheet copy' : name">
          <colgroup>
            <col v-for="(_, j) in grid.rows[0]" :key="j" :style="{ width: colWidth(j) }" />
          </colgroup>
          <tbody>
            <template v-for="(r, i) in grid.rows" :key="i">
              <tr v-if="rooms?.[i]" class="room" aria-hidden="true">
                <td :colspan="columns" :style="{ height: rooms[i] + 'px' }"></td>
              </tr>
              <tr>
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
            </template>
          </tbody>
        </table>
      </div>
      <div v-if="active" class="beside">
        <small v-if="copied">Spreadsheet copy · Changes in the spreadsheet won’t update this table.</small>
        <small v-if="locked">Original table · Kept as it is</small>
        <small v-else-if="grid.original">Edit cell text here. The original table layout stays in the copy.</small>
        <details v-else>
          <summary>Table options · Row {{ row + 1 }}, column {{ column + 1 }}</summary>
          <fieldset :disabled="disabled">
            <legend>Appearance</legend>
            <label
              ><input type="checkbox" :checked="grid.header" @change="patch((g) => (g.header = !g.header))" /> Heading row</label
            >
            <label v-if="grid.header"
              >Heading colour
              <select aria-label="Heading colour" :value="design.heading ?? ''" @change="option('heading', $event)">
                <option value="">Light blue</option>
                <option value="1E3A5F">Navy</option>
                <option value="115E59">Teal</option>
                <option value="63396B">Plum</option>
              </select>
            </label>
            <label
              >Borders
              <select aria-label="Table borders" :value="design.borders ?? ''" @change="option('borders', $event)">
                <option value="">Grid</option>
                <option value="rows">Rows only</option>
                <option value="none">None</option>
              </select>
            </label>
            <label
              ><input
                type="checkbox"
                aria-label="Shade alternate rows"
                :disabled="grid.rows.length < 2"
                :checked="design.striped"
                @change="option('striped', $event)"
              />
              Shade alternate rows</label
            >
          </fieldset>
          <fieldset :disabled="disabled">
            <legend>Layout</legend>
            <label
              >Table width
              <input
                type="number"
                min="25"
                max="100"
                placeholder="—"
                title="25 to 100%. Clear for the standard width."
                aria-label="Table width (%)"
                :value="design.width"
                @change="option('width', $event)"
              />%</label
            >
            <label
              >Table position
              <select aria-label="Table position" :value="design.position ?? ''" @change="option('position', $event)">
                <option value="">Left</option>
                <option value="center">Centre</option>
                <option value="right">Right</option>
              </select>
            </label>
            <label
              >Cell padding
              <input
                type="number"
                min="0"
                max="12"
                placeholder="—"
                title="0 to 12 points. Clear for the standard spacing."
                aria-label="Cell padding (pt)"
                :value="design.padding"
                @change="option('padding', $event)"
              />
              pt</label
            >
            <label
              >Vertical alignment
              <select aria-label="Vertical alignment" :value="design.vertical ?? ''" @change="option('vertical', $event)">
                <option value="">Top</option>
                <option value="center">Middle</option>
                <option value="bottom">Bottom</option>
              </select>
            </label>
            <label
              ><input
                type="checkbox"
                aria-label="Keep each row together"
                :checked="design.keepRows"
                @change="option('keepRows', $event)"
              />
              Keep each row together in Word and PDF</label
            >
          </fieldset>
          <fieldset :disabled="disabled">
            <legend>Rows and columns</legend>
            <label
              >Column alignment
              <select aria-label="Column alignment" :value="design.columns?.[column] ?? ''" @change="option('columns', $event)">
                <option value="">Left</option>
                <option value="center">Centre</option>
                <option value="right">Right</option>
              </select>
            </label>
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
                  if (g.design?.columns?.length) g.design.columns.push('');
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
      </div>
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
  position: relative;
}
/* What stands between two pages. */
.room td {
  padding: 0;
  border: 0;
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
  padding: 3pt 5.4pt;
  vertical-align: top;
}
textarea {
  display: block;
  field-sizing: content;
  resize: none;
  min-height: 1lh;
  font: inherit;
  text-align: inherit;
  width: 100%;
  background: transparent;
  color: inherit;
  padding: 0;
  margin-bottom: var(--thicker, 0);
  border: 0;
}
.active:focus-within {
  box-shadow: inset 0 0 0 2px #0563c1;
}
/* Below the table and over the words that follow, so that the table keeps its height on the page. */
.beside {
  position: absolute;
  z-index: 3;
  top: 100%;
  inset-inline-start: 0;
  max-width: 100%;
  max-height: 40vh;
  overflow: auto;
  padding: 4px 8px;
  font-family: var(--font);
  color: #1a1d24;
  background: #ffffff;
  border: 1px solid #d5dce3;
  border-radius: 8px;
  box-shadow: 0 4px 16px rgb(21 40 33 / 14%);
}
details {
  font-size: 12px;
}
summary {
  cursor: pointer;
  color: #0563c1;
}
fieldset {
  min-width: 0;
  margin: 0;
  padding: 8px 0;
  border: none;
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: center;
}
legend {
  font-weight: 600;
  padding-top: 8px;
}
label {
  display: inline-flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
}
input[type='number'] {
  width: 5em;
}
small {
  font-size: 12px;
  color: #4a5568;
}
</style>
