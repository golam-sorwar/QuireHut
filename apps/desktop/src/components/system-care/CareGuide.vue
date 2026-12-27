<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { destinations, goals, recommend, recommendedGoal, type Destination, type Goal } from '@/lib/system-care/guide';
import { freshness } from '@/lib/system-care/maintenance/model';
const props = defineProps<{ context: SystemCareContext }>();
const emit = defineEmits<{ open: [destination: Destination] }>();
const now = ref(Date.now());
const picked = ref<Goal>();
watch(
  () => props.context.snapshot,
  (snapshot, _, cleanup) => {
    now.value = Date.now();
    if (!snapshot) return;
    const delay = snapshot.observedAt + freshness - now.value;
    if (delay > 0 && delay <= freshness) {
      const expiry = setTimeout(() => {
        now.value = Date.now();
      }, delay + 1);
      cleanup(() => clearTimeout(expiry));
    }
  },
  { immediate: true },
);
const choice = computed(() => picked.value ?? recommendedGoal(props.context.snapshot, now.value));
const advice = computed(() => recommend(choice.value, props.context.snapshot, now.value));
</script>
<template>
  <section class="guide" data-testid="sc-guide-screen">
    <div class="options" role="group" aria-label="What would you like help with?">
      <button
        type="button"
        class="option"
        v-for="goal in goals"
        :key="goal.id"
        :aria-pressed="choice === goal.id"
        :data-testid="'sc-goal-' + goal.id"
        @click="picked = goal.id"
      >
        <AppIcon :name="goal.icon" :size="22" /><span>{{ goal.label }}</span>
      </button>
    </div>
    <article class="answer">
      <div class="symbol"><AppIcon :name="goals.find((item) => item.id === choice)?.icon ?? 'scan'" :size="25" /></div>
      <div role="status" aria-live="polite">
        <h3>{{ advice.title }}</h3>
        <p>{{ advice.why }}</p>
      </div>
      <div class="care-actions">
        <button
          type="button"
          class="btn primary"
          data-testid="sc-suggested"
          :disabled="context.busy"
          @click="emit('open', advice.primary)"
        >
          {{ destinations[advice.primary][2] }}<AppIcon name="arrow" :size="16" />
        </button>
        <button type="button" class="btn quiet" :disabled="context.busy" @click="emit('open', advice.other)">
          {{ destinations[advice.other][2] }}
        </button>
      </div>
    </article>
  </section>
</template>
<style scoped>
.guide {
  display: grid;
  grid-template-columns: minmax(0, 0.9fr) minmax(0, 1.1fr);
  gap: 18px;
}
.options {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}
.option,
.answer {
  border-radius: var(--r-l);
  border: 1px solid var(--line);
  background: var(--panel);
  box-shadow: var(--shadow-1);
}
.option {
  padding: 16px;
  display: grid;
  gap: 9px;
  justify-items: start;
  text-align: left;
  color: var(--ink);
  font-weight: 450;
  font-size: 14px;
}
.option svg {
  color: var(--action);
}
.option:hover {
  border-color: var(--action);
}
.option[aria-pressed='true'] {
  border-color: var(--action);
  background: color-mix(in srgb, var(--action) 10%, var(--panel));
  box-shadow: inset 0 0 0 1px var(--action);
}
.answer {
  display: grid;
  align-content: center;
  justify-items: start;
  gap: 17px;
  padding: clamp(20px, 3cqw, 42px);
  background: linear-gradient(130deg, color-mix(in srgb, var(--action) 8%, var(--panel)), var(--panel) 90%);
}
.answer h3 {
  font: 500 clamp(20px, 2.4cqw, 28px)/1.2 var(--display);
  letter-spacing: -0.03em;
}
.answer p {
  font-size: 14px;
  line-height: 1.55;
  max-width: 48ch;
  color: var(--muted);
  margin: 9px 0 0;
}
@container (max-width:680px) {
  .guide {
    grid-template-columns: 1fr;
  }
  .option {
    display: flex;
    align-items: center;
    padding: 11px;
  }
}
</style>
