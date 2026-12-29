<script setup lang="ts">
import { ref } from 'vue';
import type { Picture } from './layout';
const props = defineProps<{ picture: Picture; disabled: boolean }>();
const emit = defineEmits<{ change: [picture: Picture, typed?: { place: string; before: string; after: string }] }>();
const least = 48,
  most = 600;
const pulled = ref<number>();
let start: { x: number; width: number; scale: number } | undefined;
function grab(e: PointerEvent) {
  const img = (e.currentTarget as HTMLElement).parentElement!.querySelector('img')!;
  const shown = img.getBoundingClientRect().width;
  start = { x: e.clientX, width: props.picture.width, scale: shown ? img.offsetWidth / shown : 1 };
  (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
}
function pull(e: PointerEvent) {
  if (start) pulled.value = Math.round(Math.max(least, Math.min(most, start.width + (e.clientX - start.x) * start.scale)));
}
/** One change for the whole pull, so one Undo takes it back. */
function drop() {
  const width = pulled.value;
  start = undefined;
  pulled.value = undefined;
  if (width && width !== props.picture.width) emit('change', { ...props.picture, width });
}
function describe(after: string) {
  emit('change', { ...props.picture, description: after }, { place: 'description', before: props.picture.description, after });
}
function cancel() {
  start = undefined;
  pulled.value = undefined;
}
</script>
<template>
  <figure tabindex="-1">
    <span class="frame">
      <img
        :alt="picture.description"
        :src="'data:image/png;base64,' + picture.data"
        :width="pulled ?? picture.width"
        draggable="false"
      />
      <span
        v-if="!disabled"
        class="grip"
        title="Drag to resize"
        @pointerdown.prevent="grab"
        @pointermove="pull"
        @pointerup="drop"
        @pointercancel="cancel"
      ></span>
    </span>
    <details>
      <summary>Picture options</summary>
      <label
        >Width in pixels<input
          type="range"
          min="48"
          max="600"
          step="8"
          :disabled="disabled"
          :value="picture.width"
          @change="emit('change', { ...picture, width: Number(($event.target as HTMLInputElement).value) })"
        />{{ picture.width }}</label
      >
      <label
        >Description<input
          class="input"
          type="text"
          maxlength="240"
          :disabled="disabled"
          :value="picture.description"
          @input="describe(($event.target as HTMLInputElement).value)"
      /></label>
    </details>
  </figure>
</template>
<style scoped>
figure {
  position: relative;
  margin: 0;
}
img {
  display: block;
  max-width: 100%;
  height: auto;
}
.frame {
  position: relative;
  display: block;
  width: fit-content;
  max-width: 100%;
}
.grip {
  position: absolute;
  right: -6px;
  bottom: -2px;
  width: 14px;
  height: 14px;
  background: #0563c1;
  border: 2px solid #ffffff;
  border-radius: 50%;
  cursor: nwse-resize;
  opacity: 0;
  touch-action: none;
}
/* Below the picture and over the words that follow, so that the picture keeps its height on the page. */
details {
  position: absolute;
  z-index: 3;
  top: 100%;
  inset-inline-start: 0;
  visibility: hidden;
  padding: 4px 8px;
  font: 12px var(--font);
  color: #1a1d24;
  background: #ffffff;
  border: 1px solid #d5dce3;
  border-radius: 8px;
  box-shadow: 0 4px 16px rgb(21 40 33 / 14%);
}
figure:focus-within details,
details[open] {
  visibility: visible;
}
figure:hover .grip,
figure:focus-within .grip {
  opacity: 1;
}
summary {
  cursor: pointer;
  color: var(--blue);
}
label {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-block: 8px;
  flex-wrap: wrap;
}
</style>
