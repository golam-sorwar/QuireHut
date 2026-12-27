<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { CarePhoto } from '@/bindings/CarePhoto';
import { bytes } from '@/lib/format';
import AppIcon from '@/components/AppIcon.vue';

const props = defineProps<{ group: CarePhoto[] }>();
const index = ref(1);
const modes = [
  { key: 'pair', label: 'Side by side' },
  { key: 'wipe', label: 'Slider' },
  { key: 'left', label: 'Left' },
  { key: 'right', label: 'Right' },
] as const;
const mode = ref<(typeof modes)[number]['key']>('pair');
const split = ref(50);
const zoom = ref(1);
const x = ref(50),
  y = ref(50);
const pair = computed(() => [props.group[0]!, props.group[index.value]!] as const);
const recommendation = computed(() => {
  const [a, b] = pair.value;
  const pixels = a.width * a.height - b.width * b.height;
  if (!pixels) return 'Both have the same pixel count. Check detail, edits and motion before choosing.';
  return (
    'Consider keeping the ' + (pixels > 0 ? 'left' : 'right') + ' photo. It has more pixels. Check sharpness and any edits first.'
  );
});
watch(
  () => props.group,
  () => {
    index.value = 1;
    reset();
  },
);
function reset() {
  mode.value = 'pair';
  split.value = x.value = y.value = 50;
  zoom.value = 1;
}
</script>
<template>
  <details class="inspect" data-testid="sc-inspect">
    <summary><AppIcon name="compare" :size="17" />Compare previews</summary>
    <div class="workspace">
      <div class="care-actions">
        <span class="grow">Left · Reference</span>
        <select v-if="group.length > 2" v-model.number="index" class="select" aria-label="Right preview">
          <option v-for="(photo, idx) in group.slice(1)" :key="idx" :value="idx + 1">
            Right · {{ idx + 2 }} · {{ photo.file.name }}
          </option>
        </select>
        <button type="button" class="btn quiet" @click="reset"><AppIcon name="retry" :size="16" />Reset</button>
      </div>
      <div class="care-actions" role="group" aria-label="Compare photos">
        <button
          v-for="choice in modes"
          :key="choice.key"
          class="btn quiet"
          type="button"
          :aria-pressed="choice.key === mode"
          @click="mode = choice.key"
        >
          {{ choice.label }}
        </button>
      </div>
      <div class="stage" :class="{ paired: mode === 'pair' }">
        <div
          v-for="(photo, i) in pair"
          :key="i"
          v-show="mode === 'pair' || mode === 'wipe' || (mode === 'left' && i === 0) || (mode === 'right' && i === 1)"
          :style="
            mode === 'wipe'
              ? { clipPath: i === 0 ? 'inset(0 ' + (100 - split) + '% 0 0)' : 'inset(0 0 0 ' + split + '%)' }
              : undefined
          "
        >
          <img
            :src="photo.dataUrl"
            :alt="(i === 0 ? 'Left · ' : 'Right · ') + photo.file.name"
            :style="{ transform: 'scale(' + zoom + ')', transformOrigin: x + '% ' + y + '%' }"
          />
        </div>
        <i v-if="mode === 'wipe'" aria-hidden="true" :style="{ left: split + '%' }"></i>
      </div>
      <label class="row" v-if="mode === 'wipe'"
        >Reveal left <input class="grow" type="range" min="0" max="100" step="1" v-model.number="split" /><span class="num"
          >{{ split }}%</span
        ></label
      >
      <div class="pair">
        <div v-for="(photo, i) in pair" :key="i">
          <bdi>{{ photo.file.name }}</bdi>
          <span class="hint">{{ photo.width }} × {{ photo.height }} · {{ bytes(photo.bytes) }}</span>
        </div>
      </div>
      <div class="controls">
        <label>Zoom both · {{ zoom }}×<input type="range" min="1" max="4" step="0.5" v-model.number="zoom" /></label>
        <label v-if="zoom > 1">Horizontal focus<input type="range" min="0" max="100" v-model.number="x" /></label>
        <label v-if="zoom > 1">Vertical focus<input type="range" min="0" max="100" v-model.number="y" /></label>
      </div>
      <p class="care-note"><AppIcon name="shield" :size="16" /> {{ recommendation }}</p>
      <p class="hint">Zoom enlarges the small previews. Check the originals for detail before deciding what to keep.</p>
    </div>
  </details>
</template>
<style scoped>
summary {
  display: flex;
  align-items: center;
  gap: 8px;
  cursor: pointer;
  color: var(--action);
  font-weight: 500;
  min-height: 32px;
}
summary::after {
  content: '+';
  margin-left: auto;
}
details[open] summary::after {
  content: '−';
}
select {
  max-width: min(100%, 20rem);
  text-overflow: ellipsis;
}
.workspace {
  display: grid;
  min-width: 0;
  gap: 10px;
  padding: 12px;
  background: var(--canvas);
  border-radius: var(--r);
}
.stage {
  position: relative;
  overflow: hidden;
  border-radius: var(--r);
  height: clamp(160px, 36cqw, 310px);
  background: var(--sunken);
}
.stage > div,
.stage img {
  position: absolute;
  inset: 0;
  height: 100%;
  width: 100%;
  object-fit: contain;
}
.stage > div {
  overflow: hidden;
}
.stage.paired {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 4px;
}
.stage.paired > div {
  position: relative;
}
button[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.stage i {
  position: absolute;
  inset-block: 0;
  width: 2px;
  background: var(--qh-mint);
  box-shadow: 0 0 0 1px var(--qh-forest);
}
.pair,
.controls {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
}
.pair > div,
.controls label {
  display: grid;
  gap: 4px;
  overflow-wrap: anywhere;
  font-size: 13px;
}
.pair > div:last-child {
  text-align: right;
}
.controls {
  grid-template-columns: repeat(auto-fit, minmax(min(150px, 100%), 1fr));
}
input {
  min-width: 0;
  max-width: 100%;
  accent-color: var(--action);
}
</style>
