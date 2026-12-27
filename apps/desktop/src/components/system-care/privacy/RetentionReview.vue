<script setup lang="ts">
import { computed, shallowRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { bytes } from '@/lib/format';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';
import { compareRetention, retentionSummary } from '@/lib/system-care/privacy/model';

const props = defineProps<{ context: SystemCareContext }>();
const emit = defineEmits<{ request: [request: SystemCareRequest] }>();
const baseline = shallowRef<{ time: number; values: ReturnType<typeof retentionSummary> }>();
const changes = computed(() =>
  baseline.value && props.context.snapshot
    ? compareRetention(baseline.value.values, retentionSummary(props.context.snapshot))
    : null,
);
function keep() {
  const snapshot = props.context.snapshot;
  if (snapshot && props.context.visible && !props.context.busy)
    baseline.value = { time: snapshot.observedAt, values: retentionSummary(snapshot) };
}
function display(key: string, value: boolean | number | null) {
  if (value === null) return 'Unavailable';
  if (typeof value === 'boolean') return value ? 'On' : 'Off';
  return key === 'temporaryBytes' ? bytes(value) : value.toLocaleString();
}
watch([() => props.context.visible, () => props.context.tabId], () => {
  baseline.value = undefined;
});
</script>

<template>
  <section class="care-card">
    <div class="care-actions">
      <AppIcon name="layers" :size="19" />
      <h3 class="grow">Local records</h3>
      <button
        v-if="!baseline"
        type="button"
        class="btn"
        data-testid="sc-privacy-baseline"
        :disabled="context.busy || !context.snapshot"
        @click="keep"
      >
        <AppIcon name="compare" :size="16" />Keep this reading
      </button>
      <template v-else>
        <button type="button" class="btn" :disabled="context.busy" @click="emit('request', { type: 'refresh' })">
          <AppIcon name="compare" :size="16" /> Check for changes
        </button>
        <button type="button" class="btn" @click="baseline = undefined">
          <AppIcon name="close" :size="16" /> Forget reading
        </button>
      </template>
    </div>
    <slot />
    <p v-if="!baseline" class="hint">Comparison clears when you leave.</p>
    <template v-if="baseline">
      <p class="hint">Compared with {{ new Date(baseline.time).toLocaleString() }} · Cleared when you leave this panel</p>
      <p v-if="!changes" role="status">{{ context.busy ? 'Checking…' : 'Refresh for a current reading.' }}</p>
      <p v-else-if="!changes.length" role="status">No differences found.</p>
      <ul v-else class="care-list">
        <li v-for="change in changes" :key="change.key">
          <span class="grow">{{ change.label }}<span v-if="change.uncertain"> · Coverage changed</span></span>
          <strong>{{ display(change.key, change.earlier) }} → {{ display(change.key, change.now) }}</strong>
        </li>
      </ul>
    </template>
  </section>
</template>

<style scoped>
h3 {
  font-weight: 550;
}
strong {
  font-weight: 500;
}
.care-actions > svg {
  color: var(--action);
}
</style>
