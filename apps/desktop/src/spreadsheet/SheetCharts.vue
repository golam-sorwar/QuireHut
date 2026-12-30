<script setup lang="ts">
import { ref, useId } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import FigureDrawing from './FigureDrawing.vue';
import type { SheetChart } from './figure';
import type { Spot } from '@/components/grid/grid';
/** The charts that lie on the sheet. They are moved and resized by dragging or with the arrow keys. */
const props = defineProps<{
  charts: SheetChart[];
  /** Where a cell is on the screen, and the cell at a point. */
  left: (column: number) => number;
  top: (row: number) => number;
  cellAt: (x: number, y: number) => Spot;
  scale: number;
  editable: boolean;
}>();
const chosen = defineModel<number>('chosen');
const emit = defineEmits<{
  place: [chart: SheetChart, spot: Spot, width: number, height: number];
  edit: [id: number];
  remove: [id: number];
}>();
interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}
const moved = ref<Box & { id: number }>();
const boxOf = (c: SheetChart): Box =>
  moved.value?.id === c.id
    ? moved.value
    : {
        x: props.left(c.column) + c.place.x * props.scale,
        y: props.top(c.row) + c.place.y * props.scale,
        width: c.place.width * props.scale,
        height: c.place.height * props.scale,
      };
const least = { width: 160, height: 120 };
let drag: { id: number; x: number; y: number; box: Box; size: boolean; began: boolean } | undefined;
function down(event: PointerEvent, c: SheetChart, size: boolean) {
  if (event.button) return;
  chosen.value = c.id;
  if (!props.editable) return;
  (event.currentTarget as HTMLElement).setPointerCapture?.(event.pointerId);
  drag = { id: c.id, x: event.clientX, y: event.clientY, box: { ...boxOf(c) }, size, began: false };
}
function move(event: PointerEvent) {
  if (!drag) return;
  const dx = event.clientX - drag.x,
    dy = event.clientY - drag.y;
  // A click with a trembling hand moves nothing.
  if (!drag.began && Math.hypot(dx, dy) < 4) return;
  drag.began = true;
  const { box, id, size } = drag;
  moved.value = size
    ? {
        ...box,
        id,
        width: Math.max(least.width * props.scale, box.width + dx),
        height: Math.max(least.height * props.scale, box.height + dy),
      }
    : { ...box, id, x: box.x + dx, y: box.y + dy };
}
function up(c: SheetChart) {
  const done = drag?.began && moved.value;
  drag = undefined;
  if (done) settle(c, done);
}
function settle(c: SheetChart, box: Box) {
  const spot = props.cellAt(box.x, box.y);
  emit('place', c, spot, Math.round(box.width / props.scale), Math.round(box.height / props.scale));
}
/** The new place is on its way. Until it is there the chart stays where it was let go. */
function settled() {
  if (!drag) moved.value = undefined;
}
defineExpose({ settled });
function key(event: KeyboardEvent, c: SheetChart) {
  const by = event.shiftKey ? 1 : 10;
  const [dx, dy] = { ArrowLeft: [-by, 0], ArrowRight: [by, 0], ArrowUp: [0, -by], ArrowDown: [0, by] }[event.key] ?? [0, 0];
  if (event.key === 'Enter') emit('edit', c.id);
  else if (event.key === 'Escape') chosen.value = undefined;
  else if ((event.key === 'Delete' || event.key === 'Backspace') && props.editable) emit('remove', c.id);
  else if ((dx || dy) && props.editable) {
    const box = { ...boxOf(c), id: c.id };
    if (event.altKey) {
      box.width = Math.max(least.width, box.width + dx!);
      box.height = Math.max(least.height, box.height + dy!);
    } else {
      box.x += dx!;
      box.y += dy!;
    }
    moved.value = box;
    settle(c, box);
  } else return;
  event.preventDefault();
  event.stopPropagation();
}
const nameOf = (c: SheetChart) => c.look?.title || c.title || 'Chart';
const id = useId();
</script>
<template>
  <div
    v-for="c in charts"
    :key="c.id"
    class="chart"
    role="group"
    tabindex="0"
    :aria-label="nameOf(c)"
    :aria-describedby="`${id}-${c.id} ${id}-keys`"
    :class="{ chosen: chosen === c.id, fixed: !editable }"
    :style="{
      left: boxOf(c).x + 'px',
      top: boxOf(c).y + 'px',
      width: boxOf(c).width + 'px',
      height: boxOf(c).height + 'px',
    }"
    @pointerdown.stop="down($event, c, false)"
    @pointermove.stop="move"
    @pointerup.stop="up(c)"
    @pointercancel="
      drag = undefined;
      moved = undefined;
    "
    @focus="chosen = c.id"
    @dblclick.stop="emit('edit', c.id)"
    @contextmenu.prevent.stop
    @keydown="key($event, c)"
  >
    <FigureDrawing
      v-if="c.look && c.data"
      :description-id="`${id}-${c.id}`"
      :look="c.look"
      :data="c.data"
      :width="boxOf(c).width"
      :height="boxOf(c).height"
    />
    <p v-else class="named" :id="`${id}-${c.id}`">
      <AppIcon name="chart" :size="20" /><strong>{{ nameOf(c) }}</strong
      ><span>This chart stays in the file. It can’t be drawn here.</span>
    </p>
    <template v-if="chosen === c.id">
      <span class="tools" @pointerdown.stop @dblclick.stop>
        <button
          type="button"
          class="btn quiet"
          title="Change chart (Enter)"
          aria-label="Change chart"
          @click="emit('edit', c.id)"
        >
          <AppIcon name="pen" :size="16" />
        </button>
        <button
          v-if="editable"
          type="button"
          class="btn quiet"
          title="Remove chart (Delete)"
          aria-label="Remove chart"
          @click="emit('remove', c.id)"
        >
          <AppIcon name="trash" :size="16" />
        </button>
      </span>
      <span
        v-if="editable"
        class="corner"
        title="Drag to resize"
        aria-hidden="true"
        @pointerdown.stop="down($event, c, true)"
        @pointermove.stop="move"
        @pointerup.stop="up(c)"
      />
    </template>
  </div>
  <span v-if="charts.length" :id="`${id}-keys`" class="sr"
    >Enter opens chart settings.<template v-if="editable">
      Arrows move the chart, with Alt they change its size. Delete removes it.</template
    ></span
  >
</template>
<style scoped>
.chart {
  position: absolute;
  overflow: visible;
  background: var(--panel);
  border: 1px solid var(--line-strong);
  border-radius: var(--r-s);
  cursor: move;
  touch-action: none;
  pointer-events: auto;
}
.chart.fixed {
  cursor: default;
}
.chart.chosen {
  z-index: 1;
  border-color: var(--action);
  outline: 1px solid var(--action);
}
.named {
  display: grid;
  gap: 4px;
  place-content: center;
  justify-items: center;
  height: 100%;
  margin: 0;
  padding: 12px;
  text-align: center;
  font-size: 12px;
  color: var(--muted);
}
.named strong {
  color: var(--ink);
}
.tools {
  position: absolute;
  top: 4px;
  right: 4px;
  display: flex;
  background: var(--raised);
  border-radius: var(--r-s);
  box-shadow: var(--shadow-1);
}
.corner {
  position: absolute;
  right: -7px;
  bottom: -7px;
  width: 14px;
  height: 14px;
  background: var(--action);
  border: 2px solid var(--panel);
  border-radius: 50%;
  cursor: nwse-resize;
  touch-action: none;
}
</style>
