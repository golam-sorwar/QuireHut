<script setup lang="ts">
import { ref, shallowRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import type { Resource } from '@/bindings/Resource';
import { saveSettings, savingSettings, settings } from '@/lib/store';
import { noteChange } from '@/lib/system-care/timeline';
import { policies, speeds } from '@/lib/system-care/performance/model';

import type { SystemCareContext } from '@/lib/system-care/contract';
import SpeedGuide from './SpeedGuide.vue';

const props = defineProps<{ enabled: boolean; guide?: SystemCareContext; waiting: number | null }>();
const choice = ref<Resource>(settings.resource);
const previous = shallowRef<{ from: Resource; to: Resource }>();
const message = ref('');
let changes = 0;

// A later edit owns the setting, even when it eventually returns to the same value.
watch(
  () => settings.resource,
  (value) => {
    changes++;
    choice.value = value;
    previous.value = undefined;
    message.value = '';
  },
  { flush: 'sync' },
);

async function apply(undo = false, preview?: Resource) {
  const from = settings.resource;
  const to = undo ? previous.value?.from : (preview ?? choice.value);
  if (!props.enabled || !to || to === from || savingSettings.value || (undo && previous.value?.to !== from)) return false;
  const expected = changes + 1;
  await saveSettings({ resource: to });
  if (changes !== expected || settings.resource !== to) {
    message.value = 'Speed change could not be confirmed. Check the current setting.';
    return false;
  }
  noteChange(undo ? 'speedUndo' : 'speed');
  if (!undo) previous.value = { from, to };
  message.value = speeds[to] + (undo ? ' speed restored.' : ' speed saved.');
  return true;
}
async function trySpeed(target: Resource) {
  if (!props.guide || previous.value) return false;
  return apply(false, target);
}
</script>

<template>
  <section class="care-card">
    <div class="care-actions">
      <AppIcon class="accent" name="sliders" :size="18" />
      <h3 class="grow">Job speed</h3>
      <span class="badge">{{ speeds[settings.resource] }}</span>
    </div>
    <SpeedGuide v-if="guide" :context="guide" :waiting="waiting" :change="trySpeed" :has-undo="!!previous" />
    <template v-else>
      <div class="care-actions">
        <select
          class="select grow"
          aria-label="Preview a speed"
          v-model="choice"
          :disabled="!enabled || !!savingSettings"
          data-testid="sc-performance-speed"
        >
          <option v-for="(label, value) in speeds" :value="value" :key="value">{{ label }}</option>
        </select>
        <button
          type="button"
          class="btn primary"
          :disabled="!enabled || !!savingSettings || choice === settings.resource"
          data-testid="sc-performance-apply"
          @click="apply()"
        >
          <AppIcon name="check" :size="16" />Save speed
        </button>
      </div>
      <div v-if="choice !== settings.resource" class="care-note" data-testid="sc-performance-preview">
        <span>{{ speeds[settings.resource] }} → {{ speeds[choice] }}</span>
        <p>{{ policies[choice] }} Active files continue. Pauses stay in place. More workers can use more memory.</p>
      </div>
      <p v-else class="hint">{{ policies[choice] }}</p>
    </template>
    <div class="care-actions" v-if="previous || message">
      <button
        v-if="previous"
        type="button"
        class="btn quiet"
        :disabled="!enabled || !!savingSettings"
        data-testid="sc-performance-undo"
        @click="apply(true)"
      >
        <AppIcon name="undo" :size="16" />Undo · {{ speeds[previous.from] }}
      </button>
      <button
        v-if="guide && previous"
        type="button"
        class="btn"
        :disabled="!enabled || !!savingSettings"
        data-testid="sc-guide-keep"
        @click="
          previous = undefined;
          message = 'Speed kept. Undo is no longer available.';
        "
      >
        <AppIcon name="check" :size="16" />Keep speed and dismiss undo
      </button>
      <span role="status">{{ message }}</span>
    </div>
    <slot v-if="!guide" />
  </section>
</template>
<style scoped>
.accent {
  color: var(--action);
}
</style>
