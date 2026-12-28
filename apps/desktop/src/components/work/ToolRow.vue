<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, onUpdated, provide, readonly, ref, shallowRef, useTemplateRef } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { fitting, toolRow, type Group } from './tools';
/** The one row of tools below the menus. Groups that do not fit wait behind “Show all tools”. */
const row = useTemplateRef<HTMLElement>('row'),
  all = ref(false),
  hidden = ref(false);
const groups = shallowRef<Group[]>([]);
const open = computed(() => all.value && hidden.value);
provide(toolRow, {
  all: readonly(open),
  add(group) {
    groups.value = [...groups.value, group];
    later();
    return () => (groups.value = groups.value.filter((g) => g !== group));
  },
});
/** The button that shows the rest, with a little room around it. */
const MORE = 31;
/** A line with its margins and the gap. The open row hides it, but it counts, or the row would open and close in turn. */
const LINE = 10;
function measure() {
  const room = row.value?.clientWidth ?? 0;
  // Nothing has a size before the page is laid out, or in a tab that is not shown.
  if (!room) return;
  const sizes = groups.value.map((g) => ({ rank: g.rank, width: g.width() + 1 }));
  // Tools outside a group always stay, so their room is taken first. An empty stretch gives way.
  for (const el of row.value!.children)
    if (!el.matches('.tool-group, .more, .grow'))
      sizes.push({ rank: 0, width: el.matches('.separator') ? LINE : (el as HTMLElement).offsetWidth + 1 });
  let gone = fitting(sizes, room);
  if (gone.size) gone = fitting(sizes, room - MORE);
  for (const g of groups.value) g.shown.value = !gone.has(g.rank);
  hidden.value = !!gone.size;
}
let frame = 0;
/** Once for each picture on the screen. Measuring changes the row, which would otherwise ask for the next measure. */
function later() {
  frame ||= requestAnimationFrame(() => {
    frame = 0;
    measure();
  });
}
let watcher: ResizeObserver | undefined;
onMounted(() => {
  measure();
  if (typeof ResizeObserver === 'undefined') return;
  watcher = new ResizeObserver(later);
  watcher.observe(row.value!);
});
onUpdated(later);
onBeforeUnmount(() => {
  watcher?.disconnect();
  cancelAnimationFrame(frame);
});
</script>
<template>
  <div ref="row" class="tool-row" :class="{ all: open }">
    <slot />
    <button
      v-if="hidden"
      type="button"
      class="btn quiet more"
      :title="all ? 'Show fewer tools' : 'Show all tools'"
      :aria-label="all ? 'Show fewer tools' : 'Show all tools'"
      :aria-expanded="all"
      @click="all = !all"
    >
      <AppIcon :name="all ? 'up' : 'more'" :size="18" />
    </button>
  </div>
</template>
<style scoped>
.tool-row {
  display: flex;
  flex: 1;
  align-items: center;
  gap: 1px;
  min-width: 0;
}
.tool-row.all {
  flex-wrap: wrap;
  row-gap: var(--gap-1);
}
/* It stays in sight when even the tools that never fold are wider than the row. */
.more {
  position: sticky;
  right: 0;
  z-index: 1;
  margin-left: auto;
}
.tool-row :deep(.btn.more) {
  background: var(--sunken);
}
.tool-row.all :deep(.separator) {
  display: none;
}
.tool-row :deep(.btn) {
  min-width: 28px;
  padding: 0 4px;
  color: inherit;
  background: transparent;
  border-color: transparent;
  box-shadow: none;
}
.tool-row :deep(.btn.drop) {
  padding: 0 var(--gap-1);
}
.tool-row :deep(.btn:hover:enabled),
.tool-row :deep(.btn[aria-expanded='true']) {
  background: var(--panel);
}
.tool-row :deep(.btn[aria-pressed='true']) {
  color: var(--accent);
  background: var(--panel);
  box-shadow: var(--shadow-1);
}
.tool-row :deep(.separator) {
  margin: 0 4px;
}
.tool-row :deep(:is(select, input[type='number'])) {
  flex: none;
  height: 30px;
  padding: 0 var(--gap-1);
  color: inherit;
  background: transparent;
  border: 1px solid transparent;
  border-radius: var(--r-s);
  font: var(--text) var(--font);
}
.tool-row :deep(select:hover:enabled) {
  background: var(--panel);
}
.tool-row :deep(input[type='number']) {
  width: 40px;
  padding: 0 2px;
  border-color: var(--line-strong);
  text-align: center;
  appearance: textfield;
}
.tool-row :deep(input[type='number']::-webkit-inner-spin-button) {
  display: none;
}
.tool-row :deep(:is(select, input):disabled) {
  opacity: 0.45;
}
</style>
