<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue';
import { columnName } from '@/components/grid/grid';
import type { Page } from './aside';
import { along, chartLayer } from './printCharts';
import { endsOf, HEAD_COLUMN, HEAD_ROW, plan, table, type PrintData } from './pages';
/** The whole sheet in small, with lines where a page ends. They are dragged, or moved with the arrow keys. */
const props = defineProps<{ data: PrintData; heights: number[] }>();
const page = defineModel<Page>('page', { required: true });
type Way = 'rows' | 'columns';
const view = useTemplateRef<HTMLElement>('view'),
  sheet = useTemplateRef<HTMLElement>('sheet');
const room = ref(400);
/** Where each row and column ends, with the names beside them. */
const ends = computed(() => {
  const sum = (from: number, sizes: number[]) => sizes.map((size) => (from += size));
  return {
    rows: sum(HEAD_ROW, props.heights),
    columns: sum(
      HEAD_COLUMN,
      props.data.columns.map((c) => c.width),
    ),
  };
});
const size = computed(() => ({ width: ends.value.columns.at(-1) ?? HEAD_COLUMN, height: ends.value.rows.at(-1) ?? HEAD_ROW }));
const scale = computed(() => Math.min(1, Math.max(0.2, (room.value - 24) / size.value.width)));
const fixed = computed(() => ({ rows: !!page.value.fit?.[1], columns: !!page.value.fit?.[0] }));
const lines = computed(() => {
  const own = endsOf(props.data, page.value);
  const pages = plan(props.data, page.value, props.heights).pages;
  return (['rows', 'columns'] as const).flatMap((way) => {
    const last = props.data[way].length - 1;
    const all = [...new Set(pages.map((p) => p[way].at(-1)!))].filter((at) => at < last).sort((a, b) => a - b);
    return all.map((at, i) => ({ way, at, i, own: !fixed.value[way] && own[way].has(at) }));
  });
});
type Line = (typeof lines.value)[number];
const key = { rows: 'breaks', columns: 'columnBreaks' } as const;
const source = (way: Way, at: number) => props.data[way][at]!.source;
/** Takes the break after one row or column to another one. Nothing means that it goes or comes. */
function put(way: Way, from: number | undefined, to: number | undefined) {
  const list = new Set(page.value[key[way]]);
  if (from !== undefined) {
    // A break after a hidden row is shown at the one before it.
    const low = source(way, from),
      high = props.data[way][from + 1]?.source ?? Infinity;
    for (const n of list) if (n === low || (n > low && n < high)) list.delete(n);
  }
  if (to !== undefined && to >= 0 && to < props.data[way].length - 1) list.add(source(way, to));
  page.value = { ...page.value, [key[way]]: [...list].sort((a, b) => a - b) };
}
const drag = ref<{ line: Line; to: number | undefined }>();
/** The row or column whose end is nearest. Outside of the sheet there is none. */
function nearest(way: Way, e: PointerEvent) {
  const box = sheet.value!.getBoundingClientRect(),
    list = ends.value[way];
  const point = (way === 'rows' ? e.clientY - box.top : e.clientX - box.left) / scale.value;
  if (point < (way === 'rows' ? HEAD_ROW : HEAD_COLUMN) || point > list.at(-1)! + 12) return;
  const after = list.findIndex((end) => end >= point);
  if (after < 0) return list.length - 1;
  return after && point - list[after - 1]! < list[after]! - point ? after - 1 : after;
}
function start(line: Line, e: PointerEvent) {
  if (e.button || fixed.value[line.way] || page.value.breaksOther) return;
  (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
  drag.value = { line, to: line.at };
}
const move = (e: PointerEvent) => drag.value && (drag.value.to = nearest(drag.value.line.way, e));
function drop() {
  const now = drag.value;
  drag.value = undefined;
  if (now && now.to !== now.line.at) put(now.line.way, now.line.at, now.to);
}
const place = ({ way, at }: Line) => {
  const now = drag.value?.line.way === way && drag.value.line.at === at ? drag.value.to : at;
  const px = (now === undefined ? 0 : ends.value[way][now]!) * scale.value + 'px';
  return way === 'rows' ? { top: px } : { left: px };
};
const name = ({ way, at }: Line) =>
  way === 'rows' ? `Page ends after row ${source(way, at)}` : `Page ends after column ${columnName(source(way, at))}`;
async function show(way: Way, at: number) {
  await nextTick();
  view.value?.querySelector<HTMLElement>(`[data-line="${way}-${at}"]`)?.focus();
}
function press(line: Line, e: KeyboardEvent) {
  if (fixed.value[line.way] || page.value.breaksOther) return;
  const by = { ArrowUp: -1, ArrowLeft: -1, ArrowDown: 1, ArrowRight: 1 }[e.key];
  if (e.key === 'Delete' || e.key === 'Backspace') put(line.way, line.at, undefined);
  else if (by && line.at + by >= 0 && line.at + by < props.data[line.way].length - 1) {
    put(line.way, line.at, line.at + by);
    void show(line.way, line.at + by);
  } else return;
  e.preventDefault();
}
/** A new break stands in the middle of the longest page. */
function add(way: Way) {
  const stops = [-1, ...lines.value.filter((l) => l.way === way).map((l) => l.at), props.data[way].length - 1];
  let [from, to] = [0, 0];
  for (const [i, stop] of stops.entries()) if (i && stop - stops[i - 1]! > to - from) [from, to] = [stops[i - 1]!, stop];
  const at = Math.floor((from + to) / 2);
  put(way, undefined, at);
  void show(way, at);
}
const several = (way: Way) =>
  props.data[way].length > 1 &&
  lines.value.filter((l) => l.way === way).length < props.data[way].length - 1 &&
  !fixed.value[way] &&
  !page.value.breaksOther;
function draw() {
  const all = <T,>(list: T[]) => list.map((_, i) => i);
  const [rows, columns] = [all(props.data.rows), all(props.data.columns)];
  const widths = props.data.columns.map((c) => c.width);
  const charts = chartLayer(props.data.charts ?? [], along(rows, props.heights), along(columns, widths), [HEAD_COLUMN, HEAD_ROW]);
  sheet.value?.replaceChildren(
    table(props.data, { ...page.value, headings: true, grid: true }, columns, rows, props.heights),
    ...(charts ? [charts] : []),
  );
}
watch(() => props.data, draw);
let seen: ResizeObserver | undefined;
onMounted(() => {
  draw();
  const fit = () => (room.value = view.value?.clientWidth || 400);
  fit();
  if (typeof ResizeObserver !== 'undefined') (seen = new ResizeObserver(fit)).observe(view.value!);
});
onBeforeUnmount(() => seen?.disconnect());
</script>
<template>
  <div class="stack breaks">
    <div ref="view" class="scroll field">
      <div class="whole" :style="{ width: size.width * scale + 'px', height: size.height * scale + 'px' }">
        <div
          ref="sheet"
          class="sheet-page small"
          aria-hidden="true"
          :style="{ width: size.width + 'px', height: size.height + 'px', transform: `scale(${scale})` }"
        />
        <!-- The order of the lines stays, so that a line keeps the keyboard while it moves. -->
        <button
          v-for="line in lines"
          :key="line.way + line.i"
          type="button"
          role="separator"
          class="line"
          :class="[line.way, { own: line.own, still: fixed[line.way] || page.breaksOther }]"
          :data-line="line.way + '-' + line.at"
          :style="place(line)"
          :aria-orientation="line.way === 'rows' ? 'horizontal' : 'vertical'"
          :aria-valuenow="source(line.way, line.at)"
          :aria-label="name(line)"
          :title="name(line)"
          @pointerdown="start(line, $event)"
          @pointermove="move"
          @pointerup="drop"
          @pointercancel="drag = undefined"
          @keydown="press(line, $event)"
        />
      </div>
    </div>
    <div class="row bar">
      <button type="button" class="btn" :disabled="!several('rows')" @click="add('rows')">Break between rows</button>
      <button type="button" class="btn" :disabled="!several('columns')" @click="add('columns')">Break between columns</button>
      <button
        type="button"
        class="btn"
        :disabled="!(page.breaks.length + page.columnBreaks.length) || page.breaksOther"
        @click="page = { ...page, breaks: [], columnBreaks: [] }"
      >
        Remove all
      </button>
    </div>
    <p class="hint">
      {{
        page.breaksOther
          ? 'This sheet has more page breaks than can be changed here. They stay in the file.'
          : fixed.rows || fixed.columns
            ? 'The chosen size decides where pages end. Choose another size to move these lines.'
            : 'Drag a line, or move it with the arrow keys. Delete removes your own line. A full page always ends by itself.'
      }}
    </p>
  </div>
</template>
<style scoped>
.breaks {
  display: flex;
  flex-direction: column;
  gap: 0;
}
.field {
  flex: 1;
  min-height: 0;
  padding: 12px;
}
.whole {
  position: relative;
  margin: 0 auto;
}
.small {
  transform-origin: 0 0;
}
.line {
  position: absolute;
  padding: 0;
  background: none;
  border: 0;
  touch-action: none;
}
.line::after {
  content: '';
  position: absolute;
  inset: 0;
  margin: auto;
}
.line.rows {
  left: 0;
  right: 0;
  height: 13px;
  margin-top: -8px;
  cursor: row-resize;
}
.line.rows::after {
  height: 0;
  border-top: 3px dashed #1a7fd4;
}
.line.columns {
  top: 0;
  bottom: 0;
  width: 13px;
  margin-left: -8px;
  cursor: col-resize;
}
.line.columns::after {
  width: 0;
  border-left: 3px dashed #1a7fd4;
}
.line.own::after {
  border-style: solid;
}
.line.still {
  cursor: default;
}
.bar,
.hint {
  padding: 8px 12px 0;
  background: var(--panel);
}
.bar {
  flex-wrap: wrap;
}
</style>
