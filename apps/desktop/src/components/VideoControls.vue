<script setup lang="ts">
import { computed } from 'vue';
import type { Field, Values } from '@/lib/tools';
import AppIcon from './AppIcon.vue';
import NumberInput from './NumberInput.vue';
import ToolField from './ToolField.vue';

const props = defineProps<{ fields: Field[]; all: Field[]; wrong: Record<string, string> }>();
const values = defineModel<Values>({ required: true });
const field = (key: string) => props.fields.find((f) => f.key === key);
const shape = computed(() => field('crop'));
const aspects = [
  ['none', 'Original'],
  ['landscape', '16:9'],
  ['portrait', '9:16'],
  ['square', '1:1'],
] as const;
const knobs = computed(() => props.fields.filter((f) => f.type === 'number' && ['cropX', 'cropY', 'speed'].includes(f.key)));
function reset(keys: string[]) {
  const edits = props.all.filter((f) => keys.includes(f.key)).map((f) => [f.key, f.value]);
  values.value = { ...values.value, ...Object.fromEntries(edits) };
}
</script>
<template>
  <section class="video-controls" aria-label="Video settings">
    <template v-if="shape">
      <div class="row">
        <h2 class="grow">Framing</h2>
        <button
          type="button"
          class="icon-btn"
          title="Reset framing"
          aria-label="Reset framing"
          @click="reset(['crop', 'rotation', 'flipHorizontal', 'flipVertical', 'fit', 'cropX', 'cropY'])"
        >
          <AppIcon name="retry" :size="16" />
        </button>
      </div>
      <div role="group" aria-label="Shape" data-media-field="crop" class="ratios">
        <button
          v-for="[key, label] in aspects"
          :key="key"
          type="button"
          class="btn quiet"
          :aria-pressed="values.crop === key"
          @click="values.crop = key"
        >
          {{ label }}
        </button>
      </div>
      <ToolField
        v-for="f in fields.filter((f) => f.key === 'fit' || f.key === 'rotation')"
        :key="f.key"
        :field="f"
        :data-media-field="f.key"
        v-model="values[f.key]!"
        :problem="wrong[f.key]"
      />
      <div class="mirror">
        <button
          v-for="key in ['flipHorizontal', 'flipVertical']"
          :key="key"
          type="button"
          class="btn"
          :data-media-field="key"
          :aria-pressed="values[key] === true"
          @click="values[key] = !values[key]"
        >
          {{ key === 'flipHorizontal' ? 'Flip horizontal' : 'Flip vertical' }}
        </button>
      </div>
      <p v-if="field('cropX')" class="hint">Drag the crop on the original. Only the side that extends outside the frame moves.</p>
    </template>
    <template v-for="f in knobs" :key="f.key">
      <div v-if="f.key === 'speed'" class="row">
        <h2 class="grow">Playback</h2>
        <button
          type="button"
          class="icon-btn"
          title="Reset playback"
          aria-label="Reset playback"
          @click="reset(['speed', 'mute'])"
        >
          <AppIcon name="retry" :size="16" />
        </button>
      </div>
      <div v-if="f.type === 'number'" class="knob" :data-media-field="f.key">
        <span>{{ f.key === 'speed' ? 'Speed' : f.key === 'cropX' ? 'Left to right' : 'Top to bottom' }}</span>
        <input
          type="range"
          :aria-label="f.label"
          :min="f.min"
          :max="f.max"
          :step="f.decimal ? 0.05 : 1"
          :value="Number(values[f.key] ?? (f.key === 'speed' ? 1 : 50))"
          @input="values[f.key] = ($event.target as HTMLInputElement).valueAsNumber"
        />
        <NumberInput
          :model-value="Number(values[f.key] ?? (f.key === 'speed' ? 1 : 50))"
          :invalid="!!wrong[f.key]"
          :min="f.min"
          :max="f.max"
          :label="f.label"
          :unit="f.unit"
          :step="f.decimal ? 0.05 : 1"
          @update:model-value="values[f.key] = $event"
        />
        <p v-if="wrong[f.key]" class="bad">{{ wrong[f.key] }}</p>
      </div>
    </template>
    <ToolField
      v-for="f in fields.filter((f) => f.key === 'mute')"
      :key="f.key"
      :field="f"
      :data-media-field="f.key"
      v-model="values[f.key]!"
    />
  </section>
</template>
<style scoped>
.video-controls {
  display: grid;
  gap: 10px;
  min-width: 0;
}
.ratios,
.mirror {
  display: flex;
  gap: 4px;
}
.ratios {
  background: var(--sunken);
  padding: 3px;
  border-radius: var(--r);
}
.ratios .btn,
.mirror .btn {
  flex: 1;
  font-size: var(--text-s);
  min-height: 28px;
  padding: 0 4px;
  white-space: normal;
}
.ratios .btn[aria-pressed='true'],
.mirror .btn[aria-pressed='true'] {
  background: var(--panel);
  color: var(--accent);
  box-shadow: var(--shadow-1);
  border-color: var(--accent);
}
.knob {
  display: grid;
  grid-template-columns: minmax(0, 1.3fr) minmax(46px, 1.5fr) 78px;
  gap: 6px;
  align-items: center;
  font-size: var(--text-s);
}
.knob input {
  width: 100%;
  min-width: 0;
  accent-color: var(--accent);
}
.bad {
  grid-column: 1 / -1;
}
</style>
