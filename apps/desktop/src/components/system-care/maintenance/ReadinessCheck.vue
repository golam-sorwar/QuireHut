<script setup lang="ts">
import { computed, ref } from 'vue';
import type { SystemCareSnapshot } from '@/lib/system-care/contract';
import { readiness, prepare, type Goal } from '@/lib/system-care/maintenance/readiness';
import AppIcon from '@/components/AppIcon.vue';

const props = defineProps<{
  snapshot: SystemCareSnapshot | null;
  busy: boolean;
  work: { paused: boolean; capture: boolean; busy: boolean; unsaved: boolean };
}>();
const emit = defineEmits<{ review: [task: 'space' | 'performance']; refresh: [] }>();
const goal = ref<Goal>('export');
const checks = computed(() => props.snapshot && readiness(props.snapshot, goal.value, props.work));
const steps = computed(() =>
  goal.value === 'call' || goal.value === 'presentation' || goal.value === 'trip' ? prepare[goal.value] : null,
);
const goals = [
  { id: 'call', label: 'Call', icon: 'video' },
  { id: 'presentation', label: 'Presentation', icon: 'desktop' },
  { id: 'trip', label: 'Trip', icon: 'folder' },
  { id: 'export', label: 'Export files', icon: 'save' },
  { id: 'capture', label: 'Record a video', icon: 'video' },
  { id: 'leave', label: 'Close QuireHut', icon: 'close' },
] as const;
</script>
<template>
  <div class="care-card">
    <div class="care-actions">
      <h3 class="grow">What are you about to do?</h3>
      <button type="button" class="btn" :disabled="busy" data-testid="sc-ready-refresh" @click="emit('refresh')">
        <AppIcon name="retry" :size="16" />Refresh readings
      </button>
    </div>
    <div role="group" aria-label="Next task" class="goals">
      <button
        v-for="g in goals"
        :key="g.id"
        class="btn quiet"
        type="button"
        :data-testid="'sc-ready-' + g.id"
        :aria-pressed="goal === g.id"
        @click="goal = g.id"
      >
        <AppIcon :name="g.icon" :size="18" />{{ g.label }}
      </button>
    </div>
    <template v-if="checks && snapshot && !busy">
      <div class="care-actions summary">
        <div class="grow">
          <h3 role="status" data-testid="sc-readiness-advice">{{ checks.action }}</h3>
          <p class="hint">QuireHut · {{ new Date(snapshot.observedAt).toLocaleTimeString() }}</p>
        </div>
        <button type="button" class="btn" v-if="checks.active" @click="emit('review', 'performance')">
          <AppIcon name="desktop" :size="16" />Review jobs
        </button>
        <button type="button" class="btn primary" v-if="goal === 'capture' || goal === 'export'" @click="emit('review', 'space')">
          <AppIcon name="layers" :size="16" />Estimate space
        </button>
      </div>
      <section v-if="steps" class="care-note">
        <h3>Check these yourself</h3>
        <label v-for="step in steps" :key="step" class="care-actions"><input type="checkbox" />{{ step }}</label>
      </section>
      <div class="checks">
        <div v-for="c in checks.conditions" :key="c.label" class="check-item">
          <div class="care-actions">
            <AppIcon :name="c.icon" :size="19" />
            <span class="hint grow">{{ c.label }}</span>
            <AppIcon v-if="c.attention" name="warning" class="warning" :size="18" />
          </div>
          <p class="num">{{ c.value }}</p>
          <p class="hint">{{ c.detail }}</p>
        </div>
      </div>
    </template>
    <p v-else role="status" class="hint">{{ busy ? 'Checking your workspace…' : 'Refresh for a current reading.' }}</p>
  </div>
</template>
<style scoped>
.goals {
  display: flex;
  flex-wrap: wrap;
  padding: 4px;
  background: var(--canvas);
  border-radius: var(--r);
  gap: 4px;
}
.goals button {
  flex: 1;
}
.goals [aria-pressed='true'] {
  background: var(--panel);
  color: var(--action);
  box-shadow: 0 1px 3px var(--line);
}
.summary {
  background: var(--tint);
  border-radius: var(--r);
  padding: 14px;
}
.summary h3 {
  margin-bottom: 4px;
  color: var(--tint-ink);
}
.checks {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(224px, 100%), 1fr));
  gap: 10px;
}
.check-item {
  background: var(--canvas);
  border-radius: var(--r);
  padding: 14px;
  display: grid;
  align-content: start;
  gap: 7px;
  overflow-wrap: anywhere;
}
.check-item svg {
  color: var(--action);
}
.check-item .warning {
  color: var(--warn);
}
.check-item .num {
  font: 500 17px/1.25 var(--display);
}
</style>
