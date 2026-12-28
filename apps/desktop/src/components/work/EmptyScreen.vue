<script setup lang="ts">
import AppIcon from '@/components/AppIcon.vue';
import type { IconName } from '@/lib/icons';
import type { WorkAction } from './action';
/** What a studio shows in place of its content: what is so, and what to do next. */
withDefaults(
  defineProps<{
    sentence: string;
    kind?: 'empty' | 'loading' | 'nothing' | 'error' | 'locked' | 'offline';
    detail?: string;
    primary?: WorkAction;
    example?: WorkAction;
  }>(),
  { kind: 'empty', detail: undefined, primary: undefined, example: undefined },
);
const icons = {
  empty: undefined,
  loading: undefined,
  nothing: 'search',
  error: 'warning',
  locked: 'lock',
  offline: 'shield',
} as const satisfies Record<string, IconName | undefined>;
</script>
<template>
  <section class="stack state" :class="kind" :role="kind === 'error' ? 'alert' : 'status'" :aria-busy="kind === 'loading'">
    <span v-if="kind === 'loading'" class="wait" aria-hidden="true" />
    <AppIcon v-else-if="icons[kind]" :name="icons[kind]!" :size="28" />
    <p>{{ sentence }}</p>
    <small v-if="detail">{{ detail }}</small>
    <button v-if="primary" type="button" class="btn primary" :disabled="primary.disabled" @click="primary.run()">
      {{ primary.label }}
    </button>
    <button v-if="example" type="button" class="btn quiet" :disabled="example.disabled" @click="example.run()">
      {{ example.label }}
    </button>
    <slot />
  </section>
</template>
<style scoped>
section {
  justify-items: center;
  text-align: center;
  padding: var(--gap-6) var(--gap-4);
  margin: auto;
  overflow-wrap: anywhere;
  grid-template-columns: minmax(0, 1fr);
}
p {
  font: 600 var(--text-l) / 1.4 var(--display);
  text-wrap: balance;
}
.empty p {
  font-size: var(--text-xl);
}
small {
  max-width: 420px;
  color: var(--muted);
  font-size: var(--text);
  line-height: 1.5;
}
svg {
  color: var(--accent, var(--muted));
}
.error svg {
  color: var(--danger);
}
button {
  white-space: normal;
  max-width: 100%;
}
.wait {
  width: 24px;
  height: 24px;
  border: 2px solid var(--line);
  border-top-color: var(--accent, var(--action));
  border-radius: 50%;
  animation: turn 0.9s linear infinite;
}
@keyframes turn {
  to {
    rotate: 1turn;
  }
}
</style>
