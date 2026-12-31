<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import type { WorkAction } from './action';

defineProps<{ name: string; state: string; primary: WorkAction; actions?: readonly WorkAction[] }>();

const bar = ref<HTMLElement>(),
  choices = ref<HTMLElement>(),
  more = ref<HTMLButtonElement>();
const narrow = ref(false),
  open = ref(false);
let observer: ResizeObserver | undefined;

function first() {
  choices.value?.querySelector<HTMLButtonElement>('.actions button:not([disabled])')?.focus();
}

function measure() {
  const width = bar.value?.clientWidth;
  if (!width) return;
  const compact = width <= 840;
  if (narrow.value === compact) return;
  const focused = choices.value?.contains(document.activeElement);
  narrow.value = compact;
  open.value = false;
  if (focused) void nextTick(() => (narrow.value ? more.value?.focus() : first()));
}

onMounted(() => {
  measure();
  if (typeof ResizeObserver === 'undefined' || !bar.value) return;
  observer = new ResizeObserver(measure);
  observer.observe(bar.value);
});
onBeforeUnmount(() => observer?.disconnect());

function dismiss() {
  if (!open.value) return;
  open.value = false;
  // A panel opened from More must return to the disclosure, not a removed button.
  more.value?.focus();
}

function toggle() {
  if (open.value) return dismiss();
  more.value?.focus();
  open.value = true;
  void nextTick(first);
}

function escape(event: KeyboardEvent) {
  if (!open.value || event.defaultPrevented) return;
  event.preventDefault();
  event.stopPropagation();
  dismiss();
}

function choose(action: WorkAction) {
  dismiss();
  action.run();
}

function leave(event: FocusEvent) {
  if (!choices.value?.contains(event.relatedTarget as Node | null)) open.value = false;
}
</script>

<template>
  <header ref="bar" class="row bar">
    <div class="grow">
      <h1 class="clip" :title="name">{{ name }}</h1>
      <p class="muted" role="status">{{ state }}</p>
    </div>
    <div v-if="actions?.length" ref="choices" class="choices" @focusout="leave" @keydown.esc="escape">
      <button v-if="narrow" ref="more" class="btn quiet" type="button" :aria-expanded="open" @mousedown.prevent @click="toggle">
        More <AppIcon name="chevron-down" :size="16" />
      </button>
      <div v-if="!narrow || open" class="row actions" :class="{ popup: narrow }">
        <button
          v-for="action in actions"
          :key="action.label"
          class="btn quiet"
          type="button"
          :disabled="action.disabled"
          @mousedown="open && $event.preventDefault()"
          @click="choose(action)"
        >
          {{ action.label }}
        </button>
      </div>
    </div>
    <button class="btn primary" type="button" :disabled="primary.disabled" @click="primary.run()">{{ primary.label }}</button>
  </header>
</template>

<style scoped>
.bar {
  flex: none;
  flex-wrap: wrap;
  padding: var(--gap-2) var(--gap-4);
  background: var(--panel);
  border-bottom: 1px solid var(--line);
}
.grow {
  min-width: min(120px, 100%);
}
h1 {
  font-size: var(--text-l);
}
p {
  font-size: var(--text-s);
  overflow-wrap: anywhere;
}
button {
  font-size: var(--text);
  padding-inline: 12px;
  max-width: 100%;
  white-space: normal;
  overflow-wrap: anywhere;
}
.choices {
  position: relative;
  max-width: 100%;
  margin-left: auto;
}
.actions {
  flex-wrap: wrap;
  gap: 4px;
}
.popup {
  position: absolute;
  z-index: 20;
  top: calc(100% + 4px);
  right: 0;
  display: grid;
  min-width: 160px;
  width: max-content;
  max-width: 240px;
  max-height: 60vh;
  overflow: auto;
  padding: 4px;
  background: var(--raised);
  border: 1px solid var(--line);
  border-radius: var(--r);
  box-shadow: var(--shadow-2);
}
.popup button {
  justify-content: flex-start;
  text-align: left;
}
</style>
