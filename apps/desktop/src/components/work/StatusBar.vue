<script setup lang="ts">
import AppIcon from '@/components/AppIcon.vue';
/** The slim last line of every studio: facts on the left, zoom on the right. */
const props = defineProps<{ fit?: () => void; whole?: () => void }>();
const zoom = defineModel<number>('zoom');
const steps = [50, 70, 80, 90, 100, 120, 150, 200];
const least = steps[0]!,
  most = steps.at(-1)!;
function step(by: 1 | -1) {
  const now = zoom.value ?? 100;
  zoom.value = (by > 0 ? steps.find((n) => n > now) : steps.findLast((n) => n < now)) ?? now;
}
function choose(event: Event) {
  const input = event.target as HTMLSelectElement;
  const fits = { fit: props.fit, whole: props.whole }[input.value];
  if (!fits) zoom.value = Number(input.value);
  else {
    fits();
    input.value = String(zoom.value);
  }
}
</script>
<template>
  <footer class="status-bar">
    <div class="facts"><slot /></div>
    <div class="right">
      <slot name="right" />
      <div v-if="zoom !== undefined" class="zoom">
        <button
          type="button"
          class="btn quiet"
          title="Zoom out"
          aria-label="Zoom out"
          :disabled="zoom <= least"
          @click="step(-1)"
        >
          <AppIcon name="minus" :size="16" />
        </button>
        <select :value="zoom" aria-label="Zoom" title="Zoom" @change="choose">
          <option v-if="fit" value="fit">Fit width</option>
          <option v-if="whole" value="whole">Whole page</option>
          <option v-if="!steps.includes(zoom)" :value="zoom">{{ Math.round(zoom) }}%</option>
          <option v-for="n in steps" :key="n" :value="n">{{ n }}%</option>
        </select>
        <button type="button" class="btn quiet" title="Zoom in" aria-label="Zoom in" :disabled="zoom >= most" @click="step(1)">
          <AppIcon name="plus" :size="16" />
        </button>
      </div>
    </div>
  </footer>
</template>
<style scoped>
.status-bar {
  display: flex;
  flex: none;
  align-items: center;
  gap: var(--gap-4);
  min-height: var(--bar);
  padding: 0 var(--gap-2) 0 var(--gap-4);
  color: var(--muted);
  background: var(--panel);
  border-top: 1px solid var(--line);
  font-size: var(--text-s);
}
.facts,
.right,
.zoom {
  display: flex;
  align-items: center;
  min-width: 0;
}
.facts {
  flex: 1;
  gap: var(--gap-4);
  overflow: hidden;
  white-space: nowrap;
}
.right {
  gap: var(--gap-3);
  max-width: 60%;
}
.zoom {
  flex: none;
}
.status-bar :deep(.btn) {
  min-height: 26px;
  padding: 0 8px;
  font-size: var(--text-s);
}
.zoom select {
  height: 26px;
  padding: 0 var(--gap-1);
  color: inherit;
  background: none;
  border: 0;
  border-radius: var(--r-s);
  font: var(--text-s) var(--font);
  font-variant-numeric: tabular-nums;
}
.zoom select:hover {
  background: var(--sunken);
}
</style>
