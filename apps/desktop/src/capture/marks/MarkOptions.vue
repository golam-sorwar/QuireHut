<script setup lang="ts">
/** Shared controls for choosing marking tools, ink style, hide mode and history actions. */
import { computed } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ColourField from '@/components/ColourField.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import SliderField from '@/components/SliderField.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import type { IconName } from '@/lib/icons';
import { isFillableKind, type MarkHideMode, type MarkTool } from './marks';

const props = withDefaults(
  defineProps<{
    tool: MarkTool;
    colour: string;
    width: number;
    fill: boolean;
    opacity: number;
    hideMode: MarkHideMode;
    canUndo?: boolean;
    canRedo?: boolean;
    hasSelection?: boolean;
    hasMarks?: boolean;
    disabled?: boolean;
    showHistory?: boolean;
  }>(),
  {
    canUndo: false,
    canRedo: false,
    hasSelection: false,
    hasMarks: false,
    disabled: false,
    showHistory: true,
  },
);

const emit = defineEmits<{
  'update:tool': [tool: MarkTool];
  'update:colour': [colour: string];
  'update:width': [width: number];
  'update:fill': [fill: boolean];
  'update:opacity': [opacity: number];
  'update:hideMode': [mode: MarkHideMode];
  undo: [];
  redo: [];
  remove: [];
  clear: [];
}>();

const tools: { value: MarkTool; label: string; icon: IconName }[] = [
  { value: 'select', label: 'Select', icon: 'cursor' },
  { value: 'rectangle', label: 'Rectangle', icon: 'rect' },
  { value: 'ellipse', label: 'Ellipse', icon: 'ellipse' },
  { value: 'line', label: 'Line', icon: 'line' },
  { value: 'arrow', label: 'Arrow', icon: 'arrow' },
  { value: 'polyline', label: 'Freehand', icon: 'ink' },
  { value: 'highlight', label: 'Highlight', icon: 'highlight' },
  { value: 'step', label: 'Step', icon: 'plus' },
  { value: 'callout', label: 'Callout', icon: 'note' },
  { value: 'spotlight', label: 'Spotlight', icon: 'contrast' },
  { value: 'magnify', label: 'Magnify', icon: 'search' },
  { value: 'text', label: 'Text', icon: 'text' },
  { value: 'hide', label: 'Hide', icon: 'hide' },
];

const hideOptions: { value: MarkHideMode; label: string }[] = [
  { value: 'opaque', label: 'Solid' },
  { value: 'pixelate', label: 'Pixels' },
  { value: 'blur', label: 'Blur' },
];

const canFill = computed(() => isFillableKind(props.tool));
const widthPercent = computed(() => Math.round(props.width * 1000) / 10);
const opacityPercent = computed(() => Math.round(props.opacity * 100));
</script>

<template>
  <div class="mark-options" :aria-disabled="disabled ? 'true' : undefined">
    <section class="group">
      <span class="label">Tool</span>
      <div class="tool-grid" role="radiogroup" aria-label="Marking tool">
        <button
          v-for="item in tools"
          :key="item.value"
          type="button"
          class="tool-btn"
          role="radio"
          :aria-checked="tool === item.value"
          :aria-label="item.label"
          :title="item.label"
          :disabled="disabled"
          @click="emit('update:tool', item.value)"
        >
          <AppIcon :name="item.icon" :size="16" />
          <span>{{ item.label }}</span>
        </button>
      </div>
    </section>

    <template v-if="tool === 'hide'">
      <section class="group">
        <span class="label">Hide with</span>
        <SegmentedControl
          label="Hide with"
          :model-value="hideMode"
          :options="hideOptions"
          @update:model-value="emit('update:hideMode', $event)"
        />
        <p v-if="hideMode !== 'opaque'" class="note warn">
          <AppIcon name="warning" :size="16" />
          <span>Blurred or pixelated text can sometimes be recovered. Use Solid for private information.</span>
        </p>
      </section>
    </template>

    <template v-else>
      <section class="group">
        <span class="label">Colour</span>
        <ColourField label="Mark colour" :model-value="colour" @update:model-value="emit('update:colour', $event)" />
      </section>

      <SliderField
        v-if="tool !== 'text'"
        label="Line width"
        :model-value="widthPercent"
        :min="0.1"
        :max="6"
        :step="0.1"
        unit="%"
        @update:model-value="emit('update:width', $event / 100)"
      />

      <SliderField
        label="Opacity"
        :model-value="opacityPercent"
        :min="5"
        :max="100"
        :step="1"
        unit="%"
        @update:model-value="emit('update:opacity', $event / 100)"
      />

      <ToggleSwitch
        v-if="canFill"
        label="Filled"
        :model-value="fill"
        :disabled="disabled"
        @update:model-value="emit('update:fill', $event)"
      />
    </template>

    <div v-if="showHistory || hasSelection || hasMarks" class="actions">
      <button
        v-if="showHistory"
        type="button"
        class="btn"
        :disabled="disabled || !canUndo"
        aria-label="Undo"
        @click="emit('undo')"
      >
        <AppIcon name="undo" :size="16" />Undo
      </button>
      <button
        v-if="showHistory"
        type="button"
        class="btn"
        :disabled="disabled || !canRedo"
        aria-label="Redo"
        @click="emit('redo')"
      >
        <AppIcon name="redo" :size="16" />Redo
      </button>
      <button
        v-if="hasSelection"
        type="button"
        class="btn"
        :disabled="disabled"
        aria-label="Remove selected mark"
        @click="emit('remove')"
      >
        <AppIcon name="trash" :size="16" />Remove
      </button>
      <button v-if="hasMarks" type="button" class="btn" :disabled="disabled" aria-label="Clear all marks" @click="emit('clear')">
        Clear
      </button>
    </div>
  </div>
</template>

<style scoped>
.mark-options {
  display: grid;
  gap: var(--gap-3, 12px);
  color: var(--ink);
}
.group {
  display: grid;
  gap: var(--gap-2, 8px);
}
.tool-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 6px;
}
.tool-btn {
  display: flex;
  align-items: center;
  gap: 6px;
  min-height: 32px;
  padding: 5px 8px;
  border: 1px solid var(--line);
  border-radius: var(--r-s, 6px);
  background: var(--panel);
  color: var(--ink);
  font-size: var(--text, 13px);
  text-align: left;
  transition:
    background var(--fast),
    border-color var(--fast),
    color var(--fast);
}
.tool-btn:hover:not(:disabled) {
  background: var(--sunken);
  border-color: var(--line-strong);
}
.tool-btn[aria-checked='true'] {
  background: var(--tint);
  border-color: var(--action);
  color: var(--tint-ink);
  font-weight: 600;
}
.tool-btn:disabled {
  opacity: 0.5;
}
.note.warn {
  display: flex;
  gap: 8px;
  align-items: flex-start;
  padding: 8px 10px;
  border-radius: var(--r-s, 6px);
  background: var(--warn-tint);
  color: var(--warn);
  font-size: var(--text-s, 12px);
}
.actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  padding-top: 6px;
  border-top: 1px solid var(--line);
}
</style>
