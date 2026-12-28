<script setup lang="ts">
import { computed, inject, nextTick, ref, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import EmptyScreen from '@/components/work/EmptyScreen.vue';
import { remembered } from '@/components/work/panels';
import SplitLine from './SplitLine.vue';
import { sessionKey } from './session';
/** The list of an area. It always stands beside the slim bar, with a search field and a way to add something. */
const props = defineProps<{
  title: string;
  label: string;
  search: string;
  /** The name of what “+” adds. Without it there is nothing to add. */
  add?: string;
  full?: boolean;
  total: number;
  found: number;
  /** Said when there is nothing in the list yet. */
  empty: string;
  detail?: string;
  loading?: string;
  problem?: string;
  /** The chosen entry. It is brought into view when it changes. */
  chosen?: number;
}>();
const emit = defineEmits<{ add: []; retry: [] }>();
const query = defineModel<string>('query', { required: true });
const session = inject(sessionKey, undefined);
const sidebar = session?.sidebar ?? ref(false),
  list = session?.list ?? ref(true);
const width = remembered('api.listWidth', 236);
const box = useTemplateRef<HTMLElement>('box'),
  field = useTemplateRef<HTMLInputElement>('field');
const state = computed(() =>
  props.problem ? 'error' : props.loading ? 'loading' : !props.total ? 'empty' : props.found ? '' : 'nothing',
);
// In a narrow window the list lies over the work. The focus goes back to where it came from.
let owner: Element | null = null;
watch(
  sidebar,
  (open) => {
    if (open) owner = document.activeElement;
    else if (box.value?.contains(document.activeElement)) (owner as HTMLElement | null)?.focus();
  },
  { flush: 'sync' },
);
watch(
  () => props.chosen,
  () =>
    void nextTick(() =>
      box.value?.querySelector('.rows [aria-pressed="true"]')?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' }),
    ),
);
const entries = () => [...(box.value?.querySelectorAll<HTMLElement>('.rows .branch') ?? [])];
function arrows(event: KeyboardEvent) {
  const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
  if (!step || event.defaultPrevented || event.altKey) return;
  const all = entries(),
    at = all.indexOf(event.target as HTMLElement);
  if (at < 0) return;
  event.preventDefault();
  (all[at + step] ?? (step < 0 ? field.value : undefined))?.focus();
}
function pick(event: Event) {
  if ((event.target as HTMLElement).closest('.branch[aria-pressed]')) sidebar.value = false;
}
function clear() {
  query.value = '';
  field.value?.focus();
}
function escape(event: Event) {
  if (!query.value) return;
  event.stopPropagation();
  query.value = '';
}
defineExpose({ box, focus: () => field.value?.focus() });
</script>
<template>
  <aside
    ref="box"
    class="rail"
    :class="{ shown: sidebar, closed: !list }"
    :style="{ '--width': width + 'px' }"
    :aria-label="label"
    @keydown.esc.stop="sidebar = false"
  >
    <div class="line top">
      <strong class="grow clip">{{ title }}</strong>
      <slot name="actions" />
      <button v-if="add" class="btn quiet" type="button" :title="add" :aria-label="add" :disabled="full" @click="emit('add')">
        <AppIcon name="plus" :size="18" />
      </button>
      <button class="btn quiet narrow" type="button" title="Close list" aria-label="Close list" @click="sidebar = false">
        <AppIcon name="close" :size="18" />
      </button>
    </div>
    <div class="search">
      <AppIcon name="search" :size="16" />
      <input
        ref="field"
        v-model="query"
        type="search"
        class="input"
        :aria-label="search"
        placeholder="Search"
        autocomplete="off"
        spellcheck="false"
        @keydown.esc="escape"
        @keydown.down.prevent="entries()[0]?.focus()"
      />
    </div>
    <slot name="above" />
    <EmptyScreen v-if="state === 'loading'" kind="loading" :sentence="loading!" />
    <EmptyScreen
      v-else-if="state === 'error'"
      kind="error"
      :sentence="problem!"
      :example="{ label: 'Try again', run: () => emit('retry') }"
    />
    <EmptyScreen v-else-if="state === 'empty'" :sentence="empty" :detail="detail" />
    <EmptyScreen
      v-else-if="state === 'nothing'"
      kind="nothing"
      sentence="Nothing found"
      :example="{ label: 'Clear search', run: clear }"
    />
    <slot v-else name="rows">
      <div class="rows scroll" @keydown="arrows" @click="pick"><slot /></div>
    </slot>
    <SplitLine v-model="width" class="edge" label="List width" :least="180" :most="420" :start="236" :step="16" />
  </aside>
</template>
<style scoped>
.rail {
  position: relative;
  display: flex;
  flex: 0 0 min(var(--width), 40%);
  flex-direction: column;
  min-width: 0;
  background: color-mix(in srgb, var(--sunken), var(--panel) 62%);
}
.rail.closed {
  display: none;
}
.edge {
  position: absolute;
  inset: 0 0 0 auto;
}
.top {
  flex: none;
  flex-wrap: nowrap;
  gap: 0;
  min-height: 44px;
  padding: 8px 8px 4px 16px;
}
.top :deep(.btn) {
  padding: 0 8px;
}
.search {
  position: relative;
  flex: none;
  margin: 0 8px 8px;
}
.search svg {
  position: absolute;
  top: 8px;
  left: 8px;
  color: var(--muted);
  pointer-events: none;
}
.search .input {
  width: 100%;
  height: 32px;
  padding: 4px 8px 4px 32px;
  border-color: var(--line);
}
.rows {
  flex: 1;
  min-height: 0;
  padding: 0 8px 8px;
}
/* A list has less room than a whole screen, so its sentence is smaller. It starts near the search. */
.rail :deep(.state) {
  gap: 8px;
  margin: 0;
  padding: 24px 16px;
  overflow: auto;
}
.rail :deep(.state p) {
  font: 600 var(--text-m) / 1.4 var(--font);
}
.rail :deep(.state small) {
  font-size: var(--text-s);
}
@media (max-width: 959px) {
  .rail,
  .rail.closed {
    display: none;
  }
  .rail.shown {
    display: flex;
    position: absolute;
    z-index: 5;
    inset: 0 auto 0 0;
    width: min(300px, 100%);
    background: var(--panel);
    box-shadow: var(--shadow-2);
  }
}
</style>
