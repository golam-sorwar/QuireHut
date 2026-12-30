<script setup lang="ts" generic="T extends string">
import { computed, useTemplateRef } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import type { IconName } from '@/lib/icons';

export interface TabOption<V extends string = string> {
  value: V;
  label: string;
  id?: string;
  controls?: string;
  icon?: IconName;
  badge?: string | number;
  title?: string;
  disabled?: boolean;
}

const props = withDefaults(
  defineProps<{
    label: string;
    items: readonly TabOption<T>[];
    variant?: 'underline' | 'toolbar';
  }>(),
  { variant: 'underline' },
);

const model = defineModel<T | ''>({ required: true });
const strip = useTemplateRef<HTMLElement>('strip');

const focusableIndex = computed(() => {
  const active = props.items.findIndex((item) => !item.disabled && item.value === model.value);
  if (active >= 0) return active;
  return props.items.findIndex((item) => !item.disabled);
});

function tabButtons() {
  return Array.from(strip.value?.querySelectorAll<HTMLButtonElement>('[role="tab"]') ?? []);
}

function select(index: number) {
  const target = props.items[index];
  if (!target || target.disabled) return;
  model.value = target.value;
  tabButtons()[index]?.focus();
}

function currentIndex(event: KeyboardEvent) {
  const target = event.target instanceof HTMLElement ? event.target.closest<HTMLButtonElement>('[role="tab"]') : null;
  if (target) {
    const index = tabButtons().indexOf(target);
    if (index >= 0) return index;
  }
  return focusableIndex.value >= 0 ? focusableIndex.value : 0;
}

function step(event: KeyboardEvent, delta: number) {
  const count = props.items.length;
  if (!count) return;
  const start = currentIndex(event);
  for (let offset = 1; offset <= count; offset++) {
    const next = (start + delta * offset + count) % count;
    if (!props.items[next]?.disabled) {
      select(next);
      return;
    }
  }
}

function first() {
  const index = props.items.findIndex((item) => !item.disabled);
  if (index >= 0) select(index);
}

function last() {
  for (let index = props.items.length - 1; index >= 0; index--) {
    if (!props.items[index]?.disabled) {
      select(index);
      return;
    }
  }
}

function onKeydown(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
  if (event.key === 'ArrowRight') {
    event.preventDefault();
    step(event, 1);
  } else if (event.key === 'ArrowLeft') {
    event.preventDefault();
    step(event, -1);
  } else if (event.key === 'Home') {
    event.preventDefault();
    first();
  } else if (event.key === 'End') {
    event.preventDefault();
    last();
  }
}
</script>
<template>
  <div ref="strip" class="tab-strip" :class="variant" role="tablist" :aria-label="label" @keydown="onKeydown">
    <button
      v-for="(item, index) in items"
      :key="item.value"
      :id="item.id"
      type="button"
      role="tab"
      class="btn quiet tab-item"
      :disabled="item.disabled"
      :aria-selected="model === item.value"
      :aria-controls="item.controls"
      :tabindex="index === focusableIndex ? 0 : -1"
      :title="item.title"
      @click="model = item.value"
    >
      <AppIcon v-if="item.icon" :name="item.icon" :size="16" /><span>{{ item.label }}</span
      ><span v-if="item.badge !== undefined && item.badge !== ''" class="tab-badge">{{ item.badge }}</span>
    </button>
  </div>
</template>
<style scoped>
.tab-strip {
  display: flex;
  align-items: center;
  min-width: 0;
  max-width: 100%;
  overflow-x: auto;
  scrollbar-width: thin;
}
.tab-strip.underline {
  gap: 12px;
  padding: 0 12px;
  border-bottom: 1px solid var(--line);
  flex: none;
}
.tab-strip.toolbar {
  gap: 2px;
  flex: 0 1 auto;
}
.tab-item {
  flex: none;
}
.tab-strip.underline .tab-item {
  padding: 8px 1px 8px;
  border: 0;
  border-bottom: 2px solid transparent;
  border-radius: 0;
  color: var(--muted);
  font-size: 13px;
  background: none;
}
.tab-strip.underline .tab-item[aria-selected='true'] {
  color: var(--ink);
  border-color: var(--api-accent, var(--action));
  font-weight: 600;
}
.tab-strip.underline .tab-item:hover:not(:disabled) {
  color: var(--ink);
}
.tab-strip.toolbar .tab-item[aria-selected='true'] {
  background: var(--tint);
  color: var(--tint-ink);
  font-weight: 600;
}
.tab-item:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: -2px;
  border-radius: 4px;
}
.tab-badge {
  font-size: 12px;
  line-height: 1;
  padding: 2px 4px;
  border-radius: 999px;
  background: var(--sunken);
  color: var(--muted);
}
.tab-item[aria-selected='true'] .tab-badge {
  background: var(--tint);
  color: var(--tint-ink);
}
</style>
