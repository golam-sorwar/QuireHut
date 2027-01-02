<script setup lang="ts">
import { computed } from 'vue';
import type { Field, Value, Values } from '@/lib/tools';
import { treatment, treatments } from '@/lib/audioStudio';
import NumberInput from './NumberInput.vue';
import ToolField from './ToolField.vue';

const props = defineProps<{ fields: Field[]; wrong: Record<string, string>; video: boolean }>();
const values = defineModel<Values>({ required: true });
const available = computed(() => new Map(props.fields.map((f) => [f.key, f])));
const controls = (keys: string[]) => keys.flatMap((k) => available.value.get(k) ?? []);
const main = computed(() => controls(['denoise', 'noiseReduction', 'normalize', 'loudness', 'gainDb', 'limitPeaks']));
const fades = computed(() => controls(['fadeIn', 'fadeOut']));
const advanced = computed(() => controls(['channelMode', 'channels', 'sampleRate', 'audioKbps']));
const options = computed(() => controls(props.video ? [] : ['speed']));
const defaults: Record<string, number> = { loudness: -16, gainDb: 0, noiseReduction: 12, speed: 1 };
const adjust = (key: string, value: Value) => (values.value = { ...values.value, [key]: value });
</script>

<template>
  <section v-if="main.length" aria-label="Sound settings" class="sound">
    <div class="row">
      <strong class="grow">{{ video ? 'Sound' : 'Voice & levels' }}</strong>
      <button class="link" type="button" aria-label="Reset voice and levels" @click="values = treatment(values)">Reset</button>
    </div>
    <div class="presets" role="group" aria-label="Sound presets">
      <button
        v-for="option in treatments"
        :key="option.label"
        type="button"
        :title="option.hint"
        :aria-pressed="
          values.normalize === true &&
          values.loudness === option.loudness &&
          values.denoise === option.denoise &&
          (!option.denoise || (values.noiseReduction ?? 12) === 12)
        "
        @click="values = treatment(values, option)"
      >
        {{ option.label }}
      </button>
    </div>
    <div v-for="f in [...main, ...options]" :key="f.key" :data-media-field="f.key">
      <template v-if="f.type === 'number'">
        <div class="level">
          <span class="label">{{ f.label }}</span>
          <NumberInput
            :label="f.label"
            :unit="f.unit"
            :min="f.min"
            :max="f.max"
            :step="f.key === 'speed' ? 0.05 : 0.5"
            :invalid="!!wrong[f.key]"
            :placeholder="String(defaults[f.key])"
            :model-value="(values[f.key] ?? null) as number | null"
            @update:model-value="adjust(f.key, $event)"
          />
        </div>
        <input
          type="range"
          :aria-label="f.label"
          :min="f.min"
          :max="f.max"
          :step="f.key === 'speed' ? 0.05 : f.key === 'noiseReduction' ? 0.01 : 0.5"
          :value="values[f.key] ?? defaults[f.key]"
          @input="adjust(f.key, ($event.target as HTMLInputElement).valueAsNumber)"
        />
        <p v-if="wrong[f.key]" class="bad" role="alert">{{ wrong[f.key] }}</p>
        <p v-else-if="f.key === 'noiseReduction'" class="hint">Reduces steady noise. Listen for changes to speech.</p>
        <p v-else-if="f.key === 'loudness'" class="hint">Targets −1.5 dB true peak. Checks the whole clip first.</p>
        <p v-else-if="f.key === 'gainDb' && Number(values.gainDb) > 0 && !values.limitPeaks" class="hint warning">
          Raising gain can cause clipping. Turn on Limit peaks to protect loud passages.
        </p>
      </template>
      <ToolField
        v-else
        :field="f"
        :problem="wrong[f.key]"
        :model-value="values[f.key]!"
        @update:model-value="adjust(f.key, $event)"
      />
    </div>
    <div class="fades">
      <div v-for="f in fades" :key="f.key" :data-media-field="f.key">
        <ToolField :field="f" :problem="wrong[f.key]" :model-value="values[f.key]!" @update:model-value="adjust(f.key, $event)" />
      </div>
    </div>
    <details v-if="advanced.length" :open="advanced.some((f) => !!wrong[f.key]) || undefined">
      <summary class="label">Channels & quality</summary>
      <div class="channels">
        <div v-for="f in advanced" :key="f.key" :data-media-field="f.key">
          <ToolField
            :field="f"
            :problem="wrong[f.key]"
            :model-value="values[f.key]!"
            @update:model-value="adjust(f.key, $event)"
          />
        </div>
      </div>
    </details>
  </section>
</template>

<style scoped>
.sound,
.channels {
  display: grid;
  gap: 10px;
  min-width: 0;
  grid-template-columns: minmax(0, 1fr);
}
.sound {
  border-block: 1px solid var(--line);
  padding-block: 14px;
}
.presets {
  display: flex;
  flex-wrap: wrap;
  gap: 2px;
  padding: 3px;
  border-radius: var(--r);
  background: var(--sunken);
}
.presets button {
  flex: 1;
  background: transparent;
  color: var(--muted);
  border-radius: var(--r-s);
  padding: 7px 4px;
  font-size: 12px;
  font-weight: 600;
}
.presets button:hover,
.presets button[aria-pressed='true'] {
  color: var(--tint-ink);
  background: var(--raised);
  box-shadow: var(--shadow-1);
}
.level {
  display: grid;
  align-items: center;
  grid-template-columns: 1fr minmax(0, 110px);
  gap: 6px;
}
input[type='range'] {
  accent-color: var(--action);
  width: 100%;
  cursor: pointer;
  margin: 4px 0 0;
}
.hint {
  margin-top: 4px;
}
.warning {
  color: var(--danger);
}
.fades {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 96px), 1fr));
  gap: 10px;
}
summary {
  cursor: pointer;
  padding-block: 6px;
}
.channels {
  padding-top: 6px;
}
</style>
