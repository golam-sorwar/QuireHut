<script setup lang="ts">
import { onBeforeUnmount, onMounted, shallowRef } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { label } from '@/lib/shortcuts';
import type FinishedText from './FinishedText.vue';
import { blockAt, moveTo, type Block } from './move';

/** A handle beside the line under the mouse. Dragging it moves the paragraph, the item or the table. */
const props = defineProps<{ field: InstanceType<typeof FinishedText> }>();
const at = shallowRef<{ left: number; top: number; line: number }>(),
  target = shallowRef<{ left: number; top: number; width: number; line: number }>();
let block: Block | null = null,
  scroller: HTMLElement | null = null,
  y = 0,
  timer = 0;
function hover(e: PointerEvent) {
  if (block) return;
  if (e.buttons || e.pointerType === 'touch') return (at.value = undefined);
  const page = props.field.bounds(),
    u = props.field.unitAt(e.clientY);
  if (!page || !u || !blockAt(props.field.text(), u.from)) {
    if (!(e.target as HTMLElement).closest?.('.line-handle')) at.value = undefined;
    return;
  }
  if (at.value?.line !== u.from) at.value = { left: page.left - 23, top: u.el.getBoundingClientRect().top, line: u.from };
}
const away = () => {
  if (!block) at.value = undefined;
};
function down(e: PointerEvent) {
  if (e.button || !at.value) return;
  e.preventDefault();
  block = blockAt(props.field.text(), at.value.line);
  y = e.clientY;
  (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  timer = window.setInterval(roll, 40);
}
/** Near an edge the note goes on by itself. */
function roll() {
  const r = scroller?.getBoundingClientRect();
  if (!r || !target.value) return;
  const by = y < r.top + 40 ? -12 : y > r.bottom - 40 ? 12 : 0;
  if (by) {
    scroller!.scrollTop += by;
    aim();
  }
}
function aim() {
  const page = props.field.bounds(),
    u = props.field.unitAt(y);
  if (!page || !u) return;
  const b = u.el.getBoundingClientRect(),
    over = y < b.top + b.height / 2;
  target.value = { left: page.left, width: page.width, top: over ? b.top : b.bottom, line: over ? u.from : u.to + 1 };
}
function move(e: PointerEvent) {
  if (!block || (!target.value && Math.abs(e.clientY - y) < 4)) return;
  y = e.clientY;
  aim();
}
function up() {
  const own = block,
    to = target.value;
  stop();
  if (!own) return;
  const t = props.field.text();
  if (to) {
    const r = moveTo(t, own, to.line);
    if (r) props.field.apply(r);
  } else {
    // Without moving, the handle selects what it would move.
    props.field.apply({ start: t.l.start(own.from), end: t.l.start(own.to) + t.l.text[own.to]!.length });
  }
  props.field.focus();
}
function stop() {
  block = null;
  target.value = at.value = undefined;
  clearInterval(timer);
}
const escape = (e: KeyboardEvent) => {
  if (block && e.key === 'Escape') {
    e.preventDefault();
    e.stopPropagation();
    stop();
  } else if (!block) at.value = undefined;
};
onMounted(() => {
  scroller = props.field.scroller();
  scroller?.addEventListener('pointermove', hover);
  scroller?.addEventListener('scroll', away, { passive: true });
  document.addEventListener('keydown', escape, true);
});
onBeforeUnmount(() => {
  scroller?.removeEventListener('pointermove', hover);
  scroller?.removeEventListener('scroll', away);
  document.removeEventListener('keydown', escape, true);
  clearInterval(timer);
});
</script>
<template>
  <Teleport to="body">
    <button
      v-if="at"
      type="button"
      tabindex="-1"
      class="line-handle"
      :class="{ held: target }"
      aria-label="Move this part"
      :title="'Drag to move, or press ' + label('Alt+ArrowUp') + ' and ' + label('Alt+ArrowDown')"
      :style="{ left: at.left + 'px', top: at.top + 'px' }"
      @pointerdown="down"
      @pointermove="move"
      @pointerup="up"
      @pointercancel="stop"
    >
      <AppIcon name="drag" :size="16" />
    </button>
    <div
      v-if="target"
      class="line-target"
      :style="{ left: target.left + 'px', top: target.top - 1 + 'px', width: target.width + 'px' }"
    />
  </Teleport>
</template>
<style scoped>
.line-handle {
  position: fixed;
  z-index: 40;
  display: grid;
  place-items: center;
  width: 20px;
  height: 24px;
  border-radius: 6px;
  color: var(--muted);
  cursor: grab;
  touch-action: none;
}
.line-handle:hover {
  background: var(--sunken);
}
.line-handle.held {
  cursor: grabbing;
  opacity: 0;
}
.line-target {
  position: fixed;
  z-index: 40;
  height: 3px;
  border-radius: 2px;
  background: var(--action);
  pointer-events: none;
}
</style>
