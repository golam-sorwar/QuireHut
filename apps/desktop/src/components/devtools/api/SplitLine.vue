<script setup lang="ts">
/** A border between two parts that moves with the pointer or the arrow keys. */
const props = withDefaults(
  defineProps<{
    label: string;
    least: number;
    most: number;
    start: number;
    /** The line lies flat, so that it moves up and down. */
    flat?: boolean;
    /** How far the pointer goes for one unit of the value. */
    unit?: () => number;
    step?: number;
  }>(),
  { flat: false, unit: () => 1, step: 2 },
);
const value = defineModel<number>({ required: true });
const set = (to: number) => (value.value = Math.max(props.least, Math.min(props.most, to)));
let from = 0,
  first = 0;
const at = (event: PointerEvent) => (props.flat ? event.clientY : event.clientX);
function press(event: PointerEvent) {
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
  from = at(event);
  first = value.value;
}
function drag(event: PointerEvent) {
  if ((event.currentTarget as HTMLElement).hasPointerCapture(event.pointerId)) set(first + (at(event) - from) / props.unit());
}
function arrow(event: KeyboardEvent) {
  const by = { [props.flat ? 'ArrowUp' : 'ArrowLeft']: -props.step, [props.flat ? 'ArrowDown' : 'ArrowRight']: props.step }[
    event.key
  ];
  if (!by) return;
  event.preventDefault();
  set(value.value + by);
}
</script>
<template>
  <div
    class="split-line"
    :class="{ flat }"
    role="separator"
    tabindex="0"
    :aria-label="label"
    :title="label"
    :aria-orientation="flat ? 'horizontal' : 'vertical'"
    :aria-valuemin="least"
    :aria-valuemax="most"
    :aria-valuenow="Math.round(value)"
    @pointerdown="press"
    @pointermove="drag"
    @keydown="arrow"
    @dblclick="set(start)"
  />
</template>
<style scoped>
.split-line {
  position: relative;
  z-index: 1;
  flex: none;
  width: 1px;
  background: var(--line);
  cursor: col-resize;
  touch-action: none;
}
.split-line.flat {
  width: auto;
  height: 1px;
  cursor: row-resize;
}
.split-line::after {
  position: absolute;
  inset: 0 -4px;
  content: '';
}
.split-line.flat::after {
  inset: -4px 0;
}
.split-line:hover,
.split-line:focus-visible {
  background: var(--api-accent);
  outline: none;
  box-shadow: 0 0 0 1px var(--api-accent);
}
</style>
