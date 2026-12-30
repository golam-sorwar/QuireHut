<script setup lang="ts">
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

defineProps<{
  monitors: NativeMonitor[];
  nativeCaps: NativeCaptureCapabilities | null;
  unavailableNotes: CapabilityNote[];
  canTakeShot: boolean;
  shooting: boolean;
}>();
const emit = defineEmits<{ shoot: [] }>();
</script>

<template>
  <div class="stack side">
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
    <label v-if="shotSource === 'display' && monitors.length > 1" class="stack">
      Display
      <select v-model.number="selectedDisplay" class="select">
        <option v-for="m in monitors" :key="m.index" :value="m.index">{{ m.name }} ({{ m.width }} × {{ m.height }})</option>
      </select>
    </label>

    <label class="stack">
      Wait before taking it
      <select v-model.number="delay" class="select">
        <option :value="0">Not at all</option>
        <option :value="3">3 seconds</option>
        <option :value="5">5 seconds</option>
        <option :value="10">10 seconds</option>
      </select>
    </label>

    <ToggleSwitch v-if="nativeCaps?.nativePointerOption" v-model="includePointer" label="Include pointer" />
    <ToggleSwitch
      v-if="nativeCaps?.nativeShadowOption && shotSource === 'window'"
      v-model="includeShadow"
      label="Include window shadow"
    />
    <ToggleSwitch v-if="nativeCaps?.nativeScreenshot" v-model="hideWindowOnShot" label="Hide QuireHut while capturing" />
    <ToggleSwitch
      v-model="autoCopyShot"
      label="Copy to clipboard automatically"
      hint="Off by default so your clipboard is never overwritten without asking."
    />

    <label class="stack">
      Save format
      <select v-model="exportFormat" class="select">
        <option value="png">PNG (lossless)</option>
        <option value="jpeg">JPEG (smaller file)</option>
        <option value="webp">WebP (modern web)</option>
      </select>
    </label>

    <button
      type="button"
      class="btn primary"
      data-testid="take-picture-side"
      :disabled="!canTakeShot || shooting"
      @click="emit('shoot')"
    >
      {{ shooting ? 'Capturing…' : 'Take a screen picture' }}
    </button>

    <details v-if="unavailableNotes.length" class="disclosure" data-testid="device-capabilities">
      <summary>Available on this device</summary>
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
</style>
