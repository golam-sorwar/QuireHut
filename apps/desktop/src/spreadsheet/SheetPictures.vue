<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch, watchEffect } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { area, home, inside, spotOf, visibleIn, type Box, type Paper, type PlacedPicture } from './pictures';
/** The pictures in one part of the grid. They are moved and resized by dragging or with the arrow keys. */
const props = defineProps<{
  pictures: PlacedPicture[];
  paper: Paper;
  /** Where a column begins when nothing is scrolled. */
  start: (column: number) => number;
  /** The pixels of a picture: nothing while they are read, null when they can't be shown. */
  of: (key?: string) => string | null | undefined;
  editable: boolean;
  /** Goes up when the places are new. */
  settled: number;
}>();
const chosen = defineModel<number>('chosen');
/** A picture that is being moved, for all parts of the grid. */
const held = defineModel<{ id: number; dx: number; dy: number; grow: number }>('held');
const emit = defineEmits<{
  change: [step: { id: number; at?: ReturnType<typeof spotOf>; grow?: number; fit?: true }];
  describe: [id: number];
  remove: [id: number];
  want: [key: string, size: number];
  near: [picture: PlacedPicture, width: number, height: number];
}>();
const over = computed(() => !!props.paper.pane.over);
const cells = (p: PlacedPicture) => area(p, props.paper, props.start);
function boxOf(p: PlacedPicture): Box {
  const box = inside(cells(p), p),
    now = held.value;
  if (!now || now.id !== p.id) return box;
  return { x: box.x + now.dx, y: box.y + now.dy, width: box.width * now.grow, height: box.height * now.grow };
}
const here = computed(() =>
  props.pictures
    .filter((p) => (over.value ? p.id !== null && p.id === chosen.value : visibleIn(p, props.paper)))
    .map((p) => {
      const box = boxOf(p),
        { width, height } = props.paper;
      const near = box.x < width + 200 && box.y < height + 200 && box.x + box.width > -200 && box.y + box.height > -200;
      return { p, box, near, own: home(p, props.paper), data: near && p.state === 'shown' ? props.of(p.key) : null };
    }),
);
watchEffect(() => {
  if (over.value) return;
  for (const { p, box, near } of here.value)
    if (near && p.state === 'shown' && p.key) emit('want', p.key, Math.max(box.width, box.height) * (devicePixelRatio || 1));
});
/** A quarter turn lies across, so the picture is drawn with its sides changed and turned into place. */
function look(p: PlacedPicture, box: Box) {
  const turn = p.turn ?? 0,
    across = (turn >= 45 && turn < 135) || (turn >= 225 && turn < 315),
    [width, height] = across ? [box.height, box.width] : [box.width, box.height];
  const [x, y] = p.flip ?? [false, false];
  return {
    width: width + 'px',
    height: height + 'px',
    transform: `translate(-50%, -50%) rotate(${turn}deg) scale(${x ? -1 : 1}, ${y ? -1 : 1})`,
  };
}
const nameOf = (p: PlacedPicture) => p.text || 'Picture without a description';
const reason = (p: PlacedPicture) =>
  p.state === 'linked'
    ? 'This picture is kept in another file, which is not opened.'
    : p.state === 'group'
      ? 'These pictures are grouped. They stay in the file.'
      : 'This picture stays in the file. It can’t be shown here.';
const canEdit = (p: PlacedPicture) => props.editable && p.editable;

let drag: { p: PlacedPicture; x: number; y: number; size: boolean; began: boolean } | undefined;
let timer: ReturnType<typeof setTimeout> | undefined;
function down(event: PointerEvent, p: PlacedPicture, size: boolean) {
  if (event.button || p.id === null) return;
  chosen.value = p.id;
  if (!canEdit(p) || timer) return;
  (event.currentTarget as HTMLElement).setPointerCapture?.(event.pointerId);
  drag = { p, x: event.clientX, y: event.clientY, size, began: false };
}
function move(event: PointerEvent) {
  if (!drag) return;
  const dx = event.clientX - drag.x,
    dy = event.clientY - drag.y,
    id = drag.p.id!;
  // A click with a trembling hand moves nothing.
  if (!drag.began && Math.hypot(dx, dy) < 4) return;
  drag.began = true;
  if (!drag.size) held.value = { id, dx, dy, grow: 1 };
  else {
    const { width, height } = inside(cells(drag.p), drag.p);
    // The side that was pulled further counts, and the other one follows.
    const wide = (width + dx) / width,
      high = (height + dy) / height;
    held.value = { id, dx: 0, dy: 0, grow: bounded(Math.abs(dx) > Math.abs(dy) ? wide : high, width, height) };
  }
}
/** It stays large enough to be found again. */
const bounded = (grow: number, width: number, height: number) => Math.max(grow, Math.min(1, 12 / Math.max(width, height)));
function up() {
  const done = drag;
  drag = undefined;
  if (done?.began) settle(done.p);
}
function stop() {
  drag = undefined;
  held.value = undefined;
}
function settle(p: PlacedPicture) {
  const now = held.value,
    id = p.id!;
  if (!now || now.id !== id) return;
  if (now.dx || now.dy) {
    const box = cells(p),
      at = spotOf(box.x + now.dx, box.y + now.dy, props.paper);
    emit('change', { id, at, ...(now.grow === 1 ? {} : { grow: now.grow }) });
  } else if (now.grow !== 1) emit('change', { id, grow: now.grow });
  else held.value = undefined;
}
// The new place is on its way. Until it is there the picture stays where it was let go.
watch(
  () => props.settled,
  () => {
    if (!drag && !timer) held.value = undefined;
  },
);
function key(event: KeyboardEvent, p: PlacedPicture) {
  const id = p.id!,
    by = event.shiftKey ? 1 : 10;
  const [dx, dy] = { ArrowLeft: [-by, 0], ArrowRight: [by, 0], ArrowUp: [0, -by], ArrowDown: [0, by] }[event.key] ?? [0, 0];
  if (dx || dy) {
    if (canEdit(p)) {
      const old = held.value?.id === id ? held.value : { id, dx: 0, dy: 0, grow: 1 },
        box = inside(cells(p), p);
      held.value = event.altKey
        ? { ...old, grow: bounded(old.grow + (dx! + dy!) / Math.max(box.width, box.height), box.width, box.height) }
        : { ...old, dx: old.dx + dx!, dy: old.dy + dy! };
      // Several presses are one change.
      clearTimeout(timer);
      timer = setTimeout(() => {
        timer = undefined;
        settle(p);
      }, 350);
    }
  } else if (event.key === 'Enter') {
    if (canEdit(p)) emit('describe', id);
  } else if (event.key === 'Delete' || event.key === 'Backspace') {
    if (canEdit(p)) emit('remove', id);
  } else if (event.key === 'Escape') {
    clearTimeout(timer);
    timer = undefined;
    stop();
    chosen.value = undefined;
  } else return;
  event.preventDefault();
  event.stopPropagation();
}
function focused(event: FocusEvent, p: PlacedPicture, box: Box) {
  if (p.id !== null) chosen.value = p.id;
  // With the keyboard it can be anywhere on the sheet.
  if (!drag && !held.value && (event.target as HTMLElement).matches(':focus-visible'))
    emit('near', p, box.width / props.paper.scale, box.height / props.paper.scale);
}
onBeforeUnmount(() => clearTimeout(timer));
const pressed = ref(false);
/** The buttons lie below the picture, or above it at the end of the screen. */
function besides(box: Box) {
  const { width, height } = props.paper,
    below = box.y + box.height + 44 < height,
    y = below ? box.y + box.height + 6 : Math.max(0, box.y - 38);
  return { left: Math.max(0, Math.min(box.x, width - 130)) + 'px', top: Math.min(y, height - 40) + 'px' };
}
</script>
<template>
  <template v-if="over">
    <template v-for="{ p, box } in here" :key="p.id!">
      <span v-if="canEdit(p) && !held" class="tools" :style="besides(box)" @pointerdown.stop @dblclick.stop>
        <button
          type="button"
          class="btn quiet"
          title="Describe the picture (Enter)"
          aria-label="Describe the picture"
          @click="emit('describe', p.id!)"
        >
          <AppIcon name="pen" :size="16" />
        </button>
        <button
          type="button"
          class="btn quiet"
          title="Fit into its first cell"
          aria-label="Fit into its first cell"
          @click="emit('change', { id: p.id!, fit: true })"
        >
          <AppIcon name="resize" :size="16" />
        </button>
        <button
          type="button"
          class="btn quiet"
          title="Remove the picture (Delete)"
          aria-label="Remove the picture"
          @click="emit('remove', p.id!)"
        >
          <AppIcon name="trash" :size="16" />
        </button>
      </span>
      <span
        v-if="canEdit(p)"
        class="corner"
        title="Drag to resize"
        aria-hidden="true"
        :class="{ pressed }"
        :style="{ left: box.x + box.width - 7 + 'px', top: box.y + box.height - 7 + 'px' }"
        @pointerdown.stop="
          pressed = true;
          down($event, p, true);
        "
        @pointermove.stop="move"
        @pointerup.stop="
          pressed = false;
          up();
        "
        @pointercancel="
          pressed = false;
          stop();
        "
      />
    </template>
  </template>
  <template v-else>
    <div
      v-for="({ p, box, own, data }, i) in here"
      :key="p.id ?? 'x' + i"
      class="picture"
      :data-picture="p.id"
      :role="own ? (p.editable ? 'group' : 'img') : undefined"
      :aria-hidden="own ? undefined : true"
      :tabindex="own ? 0 : undefined"
      :aria-label="own ? nameOf(p) : undefined"
      :aria-describedby="own && canEdit(p) ? 'sheet-picture-keys' : undefined"
      :title="data ? p.text || undefined : `${nameOf(p)}. ${data === null ? reason(p) : 'It is being read.'}`"
      :class="{ chosen: p.id !== null && chosen === p.id, fixed: !canEdit(p), empty: !data }"
      :style="{ left: box.x + 'px', top: box.y + 'px', width: box.width + 'px', height: box.height + 'px' }"
      @pointerdown.stop="down($event, p, false)"
      @pointermove.stop="move"
      @pointerup.stop="up()"
      @pointercancel="stop()"
      @focus="focused($event, p, box)"
      @dblclick.stop="canEdit(p) && emit('describe', p.id!)"
      @contextmenu.prevent.stop
      @keydown="key($event, p)"
    >
      <img v-if="data" :src="data" alt="" draggable="false" :style="look(p, box)" />
      <span v-else-if="data === null" class="named">
        <AppIcon name="image" :size="16" />
        <span v-if="box.width > 70 && box.height > 40"
          ><strong>{{ nameOf(p) }}</strong
          ><template v-if="box.width > 170 && box.height > 70"><br />{{ reason(p) }}</template></span
        >
      </span>
    </div>
  </template>
</template>
<style scoped>
.picture {
  position: absolute;
  overflow: hidden;
  cursor: move;
  touch-action: none;
  pointer-events: auto;
}
.picture.fixed {
  cursor: default;
}
.picture.chosen,
.picture:focus-visible {
  outline: 2px solid var(--action);
  outline-offset: 0;
}
.picture.empty {
  background: var(--panel);
  border: 1px dashed var(--line-strong);
  border-radius: var(--r-s);
}
.picture img {
  position: absolute;
  left: 50%;
  top: 50%;
  max-width: none;
  display: block;
  pointer-events: none;
  user-select: none;
}
.named {
  display: grid;
  gap: 4px;
  place-content: center;
  justify-items: center;
  height: 100%;
  padding: 4px;
  overflow: hidden;
  text-align: center;
  font-size: 12px;
  line-height: 1.3;
  color: var(--muted);
}
.named strong {
  color: var(--ink);
  overflow-wrap: anywhere;
}
.tools {
  position: absolute;
  z-index: 1;
  display: flex;
  background: var(--raised);
  border-radius: var(--r-s);
  box-shadow: var(--shadow-1);
  pointer-events: auto;
}
.corner {
  position: absolute;
  width: 14px;
  height: 14px;
  background: var(--action);
  border: 2px solid var(--panel);
  border-radius: 50%;
  cursor: nwse-resize;
  touch-action: none;
  pointer-events: auto;
}
</style>
