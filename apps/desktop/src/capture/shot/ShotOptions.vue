<script setup lang="ts">
import AppIcon from '@/components/AppIcon.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import type { NativeCaptureCapabilities, NativeMonitor } from '@/lib/bridge';
import type { CapabilityNote } from '@/lib/capture';
import type { ShotSource } from './ShotStage.vue';

const shotSource = defineModel<ShotSource>('shotSource', { required: true });
const selectedDisplay = defineModel<number>('selectedDisplay', { required: true });
const delay = defineModel<number>('delay', { required: true });
const includePointer = defineModel<boolean>('includePointer', { required: true });
const includeShadow = defineModel<boolean>('includeShadow', { required: true });
const hideWindowOnShot = defineModel<boolean>('hideWindowOnShot', { required: true });
const autoCopyShot = defineModel<boolean>('autoCopyShot', { required: true });
const exportFormat = defineModel<'png' | 'jpeg' | 'webp'>('exportFormat', { required: true });

withDefaults(
  defineProps<{
    monitors: NativeMonitor[];
    nativeCaps: NativeCaptureCapabilities | null;
    unavailableNotes: CapabilityNote[];
    canTakeShot: boolean;
    shooting: boolean;
    inline?: boolean;
  }>(),
  { inline: false },
);
const emit = defineEmits<{ shoot: [] }>();
</script>

<template>
  <div class="stack side" :class="{ inline }">
    <template v-if="!inline">
      <h2>Source</h2>
      <SegmentedControl
        v-model="shotSource"
        label="Screenshot source"
        :options="[
          { value: 'area', label: 'Area' },
          { value: 'window', label: 'Window' },
          { value: 'display', label: 'Display' },
        ]"
      />
    </template>
    <label v-if="shotSource === 'display' && monitors.length > 1" class="stack">
      <template v-if="!inline">Display</template>
      <select v-model.number="selectedDisplay" class="select" :aria-label="inline ? 'Display' : undefined">
        <option v-for="m in monitors" :key="m.index" :value="m.index">{{ m.name }} ({{ m.width }} × {{ m.height }})</option>
      </select>
    </label>

    <label class="stack">
      <template v-if="inline">Delay</template>
      <template v-else>Wait before taking it</template>
      <select v-model.number="delay" class="select" :aria-label="inline ? 'Wait before taking it' : undefined">
        <option :value="0">Not at all</option>
        <option :value="3">3 seconds</option>
        <option :value="5">5 seconds</option>
        <option :value="10">10 seconds</option>
      </select>
    </label>

    <label class="stack">
      <template v-if="inline">Format</template>
      <template v-else>Save format</template>
      <select v-model="exportFormat" class="select" :aria-label="inline ? 'Save format' : undefined">
        <option value="png">PNG (lossless)</option>
        <option value="jpeg">JPEG (smaller file)</option>
        <option value="webp">WebP (modern web)</option>
      </select>
    </label>

    <ToggleSwitch
      v-if="nativeCaps?.nativePointerOption"
      v-model="includePointer"
      :label="inline ? 'Pointer' : 'Include pointer'"
      :hint="inline ? undefined : 'Include or leave out the pointer in the system screenshot.'"
    />
    <ToggleSwitch
      v-if="nativeCaps?.nativeShadowOption && shotSource === 'window'"
      v-model="includeShadow"
      :label="inline ? 'Shadow' : 'Include window shadow'"
    />
    <ToggleSwitch
      v-if="nativeCaps?.nativeScreenshot"
      v-model="hideWindowOnShot"
      :label="inline ? 'Hide QuireHut' : 'Hide QuireHut while capturing'"
    />
    <ToggleSwitch
      v-model="autoCopyShot"
      :label="inline ? 'Auto-copy' : 'Copy to clipboard automatically'"
      :hint="inline ? undefined : 'Off by default so your clipboard is never overwritten without asking.'"
    />

    <button
      type="button"
      class="btn"
      :class="{ 'icon-btn side-capture': inline }"
      :aria-label="inline ? 'Capture now' : undefined"
      :title="inline ? 'Take a screen picture' : undefined"
      data-testid="take-picture-side"
      :disabled="!canTakeShot || shooting"
      @click="emit('shoot')"
    >
      <AppIcon v-if="inline" name="crop" :size="18" />
      <template v-if="!inline">{{ shooting ? 'Capturing…' : 'Take a screen picture' }}</template>
    </button>

    <details v-if="unavailableNotes.length" class="disclosure" data-testid="device-capabilities">
      <summary>{{ inline ? 'Device' : 'Available on this device' }}</summary>
      <ul class="cap-list">
        <li v-for="n in unavailableNotes" :key="n.id">
          <strong>{{ n.label }}:</strong> {{ n.reason }}
          <span v-if="n.alternative" class="muted"> {{ n.alternative }}</span>
        </li>
      </ul>
    </details>
  </div>
</template>

<style scoped>
.disclosure {
  padding: 8px 10px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--sunken);
  font-size: 12px;
}
.disclosure summary {
  cursor: pointer;
  font-weight: 600;
  color: var(--ink);
}
.cap-list {
  margin: 8px 0 0;
  padding-inline-start: 16px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.side h2 {
  margin: 8px 0 0;
  font-size: 13px;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--muted);
}
.side h2:first-child {
  margin-top: 0;
}
.side.inline {
  display: flex;
  flex-direction: row;
  align-items: center;
  flex-wrap: nowrap;
  gap: 4px;
  min-width: 0;
  color: var(--muted);
  font-size: 12px;
}
.side.inline > * {
  flex: none;
}
.side.inline label.stack {
  display: flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
  font-size: 12px;
}
.side.inline select.select {
  height: 28px;
  max-width: 132px;
  padding: 0 4px;
  font-size: 12px;
  color: var(--ink);
}
.side.inline :deep(.toggle) {
  gap: 4px;
  min-height: 28px;
}
.side.inline :deep(.toggle .label) {
  font-weight: 400;
  font-size: 12px;
  white-space: nowrap;
  color: var(--ink);
}
.side.inline :deep(.toggle .hint) {
  display: none;
}
.side.inline .disclosure {
  padding: 3px 6px;
  white-space: nowrap;
}
.side.inline .side-capture {
  width: 30px;
  height: 28px;
  min-height: 28px;
  padding: 0;
}
</style>
