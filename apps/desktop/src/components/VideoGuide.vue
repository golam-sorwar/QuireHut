<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, useTemplateRef } from 'vue';
import type { Values } from '@/lib/tools';
import { cropGuide } from '@/lib/videoStudio';

const values = defineModel<Values>({ required: true });
const layer = useTemplateRef<HTMLElement>('layer');
const aspect = ref(0);
let resize: ResizeObserver | undefined;
onMounted(() => {
  resize = new ResizeObserver(([entry]) => {
    const rect = entry?.contentRect;
    aspect.value = rect?.height ? rect.width / rect.height : 0;
  });
  resize.observe(layer.value!);
});
onUnmounted(() => resize?.disconnect());
const guide = computed(() => cropGuide(values.value, aspect.value || 1));
const style = computed(() => {
  const { horizontal, position, size } = guide.value;
  return { [horizontal ? 'width' : 'height']: size * 100 + '%', [horizontal ? 'left' : 'top']: (1 - size) * position + '%' };
});
function set(position: number) {
  const { key, along } = guide.value;
  const value = along(Math.round(Math.min(100, Math.max(0, position))));
  if (value !== (values.value[key] ?? 50)) values.value = { ...values.value, [key]: value };
}
let drag: { pos: number; pointer: number; distance: number } | undefined;
function begin(e: PointerEvent) {
  if (e.button !== 0 || !e.isPrimary || !layer.value) return;
  const { horizontal, position, size } = guide.value;
  const rect = layer.value.getBoundingClientRect();
  const distance = (horizontal ? rect.width : rect.height) * (1 - size);
  if (distance < 1) return;
  (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  drag = { pos: position, pointer: horizontal ? e.clientX : e.clientY, distance };
}
function move(e: PointerEvent) {
  if (!drag || !(e.currentTarget as HTMLElement).hasPointerCapture(e.pointerId)) return;
  const current = guide.value.horizontal ? e.clientX : e.clientY;
  set(drag.pos + ((current - drag.pointer) / drag.distance) * 100);
}
</script>
<template>
  <div ref="layer" class="guide">
    <div v-if="aspect && guide.size < 0.999" class="kept" :style="style">
      <span
        role="slider"
        class="grab"
        tabindex="0"
        aria-label="Move the crop on the original"
        :aria-orientation="guide.horizontal ? 'horizontal' : 'vertical'"
        :aria-valuenow="guide.position"
        :aria-valuetext="guide.position + '% from the ' + (guide.horizontal ? 'left' : 'top')"
        :style="{ cursor: guide.horizontal ? 'ew-resize' : 'ns-resize' }"
        @pointerdown="begin"
        @pointermove="move"
        @lostpointercapture="drag = undefined"
        @keydown.left.stop.prevent="set(guide.position - 1)"
        @keydown.up.stop.prevent="set(guide.position - 1)"
        @keydown.right.stop.prevent="set(guide.position + 1)"
        @keydown.down.stop.prevent="set(guide.position + 1)"
        @keydown.home.stop.prevent="set(0)"
        @keydown.end.stop.prevent="set(100)"
        >{{ guide.horizontal ? '↔' : '↕' }}</span
      >
    </div>
  </div>
</template>
<style scoped>
.guide,
.kept {
  position: absolute;
  inset: 0;
  pointer-events: none;
}
.guide {
  overflow: hidden;
}
.kept {
  box-shadow:
    0 0 0 120vmax rgb(0 0 0 / 48%),
    inset 0 0 0 2px white;
  display: grid;
  place-items: center;
}
.grab {
  display: grid;
  place-items: center;
  font-size: 20px;
  color: white;
  background: rgb(0 0 0 / 68%);
  border-radius: 50%;
  width: 36px;
  height: 36px;
  touch-action: none;
  pointer-events: auto;
  user-select: none;
}
</style>
