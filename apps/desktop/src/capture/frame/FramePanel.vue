<script setup lang="ts">
/** Standalone frame controls shared by Capture and Video Studio, kept separate from marking tools. */
import { computed, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ColourField from '@/components/ColourField.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import SliderField from '@/components/SliderField.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import {
  cloneFrameConfig,
  MAX_PRESET_NAME_LENGTH,
  type FrameBgKind,
  type FrameConfig,
  type FrameLayout,
  type FramePreset,
  type FrameShape,
} from './frame';

const props = withDefaults(
  defineProps<{
    modelValue: FrameConfig;
    presets?: FramePreset[];
    canSampleFill?: boolean;
  }>(),
  {
    presets: () => [],
    canSampleFill: false,
  },
);

const emit = defineEmits<{
  'update:modelValue': [config: FrameConfig];
  'pick-picture': [];
  'save-preset': [name: string];
  'apply-preset': [preset: FramePreset];
  'delete-preset': [id: string];
  'cover-with-around': [];
}>();

const bgOptions: { value: FrameBgKind; label: string }[] = [
  { value: 'colour', label: 'One colour' },
  { value: 'gradient', label: 'Two soft colours' },
  { value: 'picture', label: 'Own picture' },
];

const shapeOptions: { value: FrameShape; label: string }[] = [
  { value: 'rectangle', label: 'Rectangle' },
  { value: 'ellipse', label: 'Ellipse' },
];

const layoutOptions: { value: FrameLayout; label: string }[] = [
  { value: 'beside', label: 'Beside' },
  { value: 'below', label: 'Below' },
  { value: 'free', label: 'Free' },
];

const presetName = ref('');

const paddingPercent = computed(() => Math.round(props.modelValue.padding * 100));
const cornerPercent = computed(() => Math.round(props.modelValue.corner * 100));
const canSavePreset = computed(() => presetName.value.trim().length > 0);

function update(patch: Partial<FrameConfig>) {
  const next = cloneFrameConfig(props.modelValue);
  Object.assign(next, patch);
  if (patch.gradient) next.gradient = [patch.gradient[0], patch.gradient[1]];
  emit('update:modelValue', next);
}

function submitPreset() {
  const name = presetName.value.trim().slice(0, MAX_PRESET_NAME_LENGTH);
  if (!name) return;
  emit('save-preset', name);
  presetName.value = '';
}
</script>

<template>
  <div class="frame-panel" role="region" aria-label="Frame settings">
    <section class="group">
      <span class="label">Background</span>
      <SegmentedControl
        label="Background kind"
        :model-value="modelValue.bgKind"
        :options="bgOptions"
        @update:model-value="update({ bgKind: $event })"
      />

      <ColourField
        v-if="modelValue.bgKind === 'colour'"
        label="Background colour"
        :model-value="modelValue.colour"
        @update:model-value="update({ colour: $event })"
      />

      <div v-else-if="modelValue.bgKind === 'gradient'" class="gradient-fields">
        <div class="sub-field">
          <span class="hint">Left</span>
          <ColourField
            label="Start colour"
            :model-value="modelValue.gradient[0]"
            @update:model-value="update({ gradient: [$event, modelValue.gradient[1]] })"
          />
        </div>
        <div class="sub-field">
          <span class="hint">Right</span>
          <ColourField
            label="End colour"
            :model-value="modelValue.gradient[1]"
            @update:model-value="update({ gradient: [modelValue.gradient[0], $event] })"
          />
        </div>
      </div>

      <div v-else class="picture-row">
        <button type="button" class="btn" data-testid="frame-pick-picture" @click="emit('pick-picture')">
          <AppIcon name="image" :size="16" />
          <span>Choose picture…</span>
        </button>
        <span v-if="modelValue.backgroundInput" class="hint">Using chosen picture</span>
      </div>
    </section>

    <section class="group">
      <SliderField
        label="Padding"
        :model-value="paddingPercent"
        :min="0"
        :max="30"
        :step="1"
        unit="%"
        :rest="5"
        @update:model-value="update({ padding: $event / 100 })"
      />
      <SliderField
        label="Corner radius"
        :model-value="cornerPercent"
        :min="0"
        :max="50"
        :step="1"
        unit="%"
        :rest="0"
        @update:model-value="update({ corner: $event / 100 })"
      />
      <ToggleSwitch label="Soft shadow" :model-value="modelValue.shadow" @update:model-value="update({ shadow: $event })" />
    </section>

    <section class="group">
      <span class="label">Shape</span>
      <SegmentedControl
        label="Shape"
        :model-value="modelValue.shape"
        :options="shapeOptions"
        @update:model-value="update({ shape: $event })"
      />
    </section>

    <section class="group">
      <span class="label">Several captures</span>
      <SegmentedControl
        label="Layout"
        :model-value="modelValue.layout"
        :options="layoutOptions"
        @update:model-value="update({ layout: $event })"
      />
      <SliderField
        label="Gap"
        :model-value="modelValue.gap"
        :min="0"
        :max="96"
        :step="2"
        unit="px"
        :rest="16"
        @update:model-value="update({ gap: $event })"
      />
    </section>

    <section class="group">
      <button
        type="button"
        class="btn wide cover-btn"
        data-testid="frame-cover-around"
        :disabled="!canSampleFill"
        @click="emit('cover-with-around')"
      >
        Cover with the colour around it
      </button>
    </section>

    <section class="group">
      <span class="label">Saved looks</span>
      <form class="preset-form" @submit.prevent="submitPreset">
        <input
          v-model="presetName"
          type="text"
          class="input preset-input"
          aria-label="Preset name"
          placeholder="Name this look"
          :maxlength="MAX_PRESET_NAME_LENGTH"
          data-testid="frame-preset-name"
        />
        <button type="submit" class="btn primary" :disabled="!canSavePreset" data-testid="frame-save-preset">Save</button>
      </form>

      <ul v-if="presets.length > 0" class="preset-list" aria-label="Saved frame looks">
        <li v-for="preset in presets" :key="preset.id" class="preset-item">
          <button
            type="button"
            class="preset-apply"
            :data-testid="`frame-apply-${preset.id}`"
            @click="emit('apply-preset', preset)"
          >
            <span
              class="swatch"
              aria-hidden="true"
              :style="
                preset.config.bgKind === 'gradient'
                  ? { background: `linear-gradient(90deg, ${preset.config.gradient[0]}, ${preset.config.gradient[1]})` }
                  : { background: preset.config.colour }
              "
            />
            <span class="preset-name">{{ preset.name }}</span>
          </button>
          <button
            type="button"
            class="preset-delete"
            :aria-label="`Delete ${preset.name}`"
            :title="`Delete ${preset.name}`"
            :data-testid="`frame-delete-${preset.id}`"
            @click="emit('delete-preset', preset.id)"
          >
            <AppIcon name="trash" :size="15" />
          </button>
        </li>
      </ul>
      <p v-else class="hint">No saved looks yet.</p>
    </section>
  </div>
</template>

<style scoped>
.frame-panel {
  display: grid;
  gap: var(--gap-3);
  color: var(--ink);
  font-size: var(--text);
}

.group {
  display: grid;
  gap: var(--gap-2);
}

.group + .group {
  padding-top: var(--gap-3);
  border-top: 1px solid var(--line);
}

.gradient-fields {
  display: grid;
  gap: var(--gap-2);
}

.sub-field {
  display: grid;
  gap: var(--gap-1);
}

.picture-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--gap-2);
}

.cover-btn {
  width: 100%;
  justify-content: center;
}

.preset-form {
  display: flex;
  gap: var(--gap-2);
}

.preset-input {
  flex: 1 1 auto;
  min-width: 0;
}

.preset-list {
  display: grid;
  gap: var(--gap-1);
  margin: 0;
  padding: 0;
  list-style: none;
}

.preset-item {
  display: flex;
  align-items: center;
  gap: var(--gap-1);
}

.preset-apply {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: var(--gap-2);
  padding: 6px 8px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--panel);
  color: var(--ink);
  text-align: left;
  transition:
    background var(--fast) var(--ease),
    border-color var(--fast) var(--ease);
}

.preset-apply:hover {
  background: var(--sunken);
  border-color: var(--line-strong);
}

.preset-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.swatch {
  flex: none;
  width: 18px;
  height: 18px;
  border-radius: 4px;
  border: 1px solid var(--line-strong);
}

.preset-delete {
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 30px;
  height: 30px;
  border: 1px solid transparent;
  border-radius: var(--r-s);
  background: transparent;
  color: var(--muted);
  transition:
    background var(--fast) var(--ease),
    color var(--fast) var(--ease);
}

.preset-delete:hover {
  background: var(--danger-tint);
  color: var(--danger);
}

.preset-apply:focus-visible,
.preset-delete:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 1px;
}

.hint {
  margin: 0;
  color: var(--muted);
  font-size: var(--text-s);
}
</style>
